use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const FIXTURE_INDEX: &[u8] =
    include_bytes!("../../../tests/registry/releases/test-0001/index.json");
const ARTIFACT: &[u8] = include_bytes!("../../../tests/conformance/artifacts/mixed.csv");
const GRAPH_NODES: &[u8] = include_bytes!("../../../tests/conformance/artifacts/graph-nodes.csv");
const GRAPH_EDGES: &[u8] = include_bytes!("../../../tests/conformance/artifacts/graph-edges.csv");

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn command(cwd: &Path, args: &[&str]) -> Output {
    fixture_command(cwd, args).output().expect("CLI starts")
}

fn fixture_command(cwd: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_datamonger"));
    command
        .current_dir(cwd)
        .env_remove("DATAMONGER_STORE")
        .args(args);
    command
}

fn report(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn server(
    responses: impl FnOnce(&str) -> Vec<(&'static str, Vec<u8>)>,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let responses = responses(&address);
    let task = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(15);
        for (headers, body) in responses {
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            Instant::now() < deadline,
                            "timed out waiting for HTTP request"
                        );
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("HTTP accept failed: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = BufReader::new(&stream);
            let mut line = String::new();
            let mut identifies_datamonger = false;
            loop {
                line.clear();
                assert_ne!(
                    request.read_line(&mut line).unwrap(),
                    0,
                    "incomplete HTTP request"
                );
                if line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("User-Agent")
                {
                    identifies_datamonger = value.trim() == "datamonger (+https://datamonger.dev)";
                }
            }
            assert!(identifies_datamonger, "missing Datamonger User-Agent");
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    (address, task)
}

fn fixture_selector(dir: &TempDir, index: &[u8], url: &str) -> String {
    let selector = json!({
        "schema_version": 1,
        "release": "test-0001",
        "index_sha256": sha256(index),
        "index_url": format!("{url}/index.json")
    });
    let path = dir.path().join("selector.json");
    fs::write(&path, serde_json::to_vec(&selector).unwrap()).unwrap();
    path.to_str().unwrap().to_owned()
}

fn fixture_index(base: &str) -> Vec<u8> {
    let mut index: Value = serde_json::from_slice(FIXTURE_INDEX).unwrap();
    index["datasets"].as_array_mut().unwrap().truncate(1);
    index["defaults"].as_array_mut().unwrap().truncate(1);
    index["datasets"][0]["artifacts"][0]["downloads"] = json!([
        {"kind": "upstream", "url": format!("{base}/bad")},
        {"kind": "upstream", "url": format!("{base}/good")}
    ]);
    serde_json::to_vec(&index).unwrap()
}

fn graph_index(base: &str) -> Vec<u8> {
    let mut index: Value = serde_json::from_slice(FIXTURE_INDEX).unwrap();
    let cases: Value =
        serde_json::from_str(include_str!("../../../tests/conformance/graphs.json")).unwrap();
    let mut graph = cases["cases"][0]["manifest"].clone();
    for artifact in graph["artifacts"].as_array_mut().unwrap() {
        let name = artifact["name"].as_str().unwrap();
        artifact["downloads"] = json!([{"kind": "upstream", "url": format!("{base}/{name}")}]);
    }
    index["schema_version"] = json!(8);
    index["datasets"].as_array_mut().unwrap().push(graph);
    serde_json::to_vec(&index).unwrap()
}

#[test]
fn stage_publishes_shared_objects_and_fetch_prefers_the_store() {
    let dir = TempDir::new().unwrap();
    let mut index: Value = serde_json::from_slice(&graph_index("https://example.invalid")).unwrap();
    let mut extra = index["datasets"][0]["artifacts"][0].clone();
    extra["name"] = json!("notes");
    index["datasets"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap()["artifacts"]
        .as_array_mut()
        .unwrap()
        .push(extra);
    index["datasets"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap()["source"] = json!("datamonger");
    let index = serde_json::to_vec(&index).unwrap();
    let selector = fixture_selector(&dir, &index, "https://example.invalid");
    let cache = dir.path().join("source-cache");
    for (namespace, bytes) in [
        ("registries", index.as_slice()),
        ("objects", GRAPH_NODES),
        ("objects", GRAPH_EDGES),
        ("objects", ARTIFACT),
    ] {
        let parent = cache.join(namespace).join("sha256");
        fs::create_dir_all(&parent).unwrap();
        fs::write(parent.join(sha256(bytes)), bytes).unwrap();
    }

    let graph = "datamonger:graph@1";
    let args = [
        "--json",
        "--offline",
        "--selector",
        &selector,
        "--cache-dir",
        "source-cache",
        "stage",
        "--into",
        "store",
        "graph@1",
        graph,
    ];
    let mut first = fixture_command(dir.path(), &args);
    let mut second = fixture_command(dir.path(), &args);
    let first = first
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let second = second
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let first = report(first.wait_with_output().unwrap());
    let second = report(second.wait_with_output().unwrap());
    assert_eq!(first["dataset_ids"], json!([graph]));
    assert_eq!(
        first["artifacts_added"].as_u64().unwrap() + second["artifacts_added"].as_u64().unwrap(),
        2
    );
    let store = dir.path().join("store");
    let stored_index = store.join("store-v1/indexes/sha256").join(sha256(&index));
    assert_eq!(fs::read(stored_index).unwrap(), index);
    let raw = store
        .join("store-v1/artifacts/sha256")
        .join(sha256(ARTIFACT));
    assert!(!raw.exists());
    let named = report(command(
        dir.path(),
        &[
            "--json",
            "--offline",
            "--selector",
            &selector,
            "--cache-dir",
            "source-cache",
            "stage",
            "--into",
            "store",
            "--artifact",
            "notes",
            graph,
        ],
    ));
    assert_eq!(named["artifacts_added"], 1);
    assert_eq!(fs::read(raw).unwrap(), ARTIFACT);

    let second = report(command(
        dir.path(),
        &[
            "--json",
            "--offline",
            "--selector",
            &selector,
            "--store-dir",
            "store",
            "--cache-dir",
            "unused-cache",
            "stage",
            "--into",
            "moved",
            graph,
        ],
    ));
    assert_eq!(second["artifacts_added"], 2);
    let retry = report(command(
        dir.path(),
        &[
            "--json",
            "--offline",
            "--selector",
            &selector,
            "--store-dir",
            "unmounted",
            "stage",
            "--into",
            "moved",
            graph,
        ],
    ));
    assert_eq!(retry["artifacts_reused"], 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let destination = dir.path().join("linked");
        fs::create_dir_all(destination.join("store-v1")).unwrap();
        symlink(&outside, destination.join("store-v1/indexes")).unwrap();
        let failed = command(
            dir.path(),
            &[
                "--offline",
                "--selector",
                &selector,
                "--store-dir",
                "store",
                "stage",
                "--into",
                "linked",
                graph,
            ],
        );
        assert!(!failed.status.success());
        assert!(String::from_utf8_lossy(&failed.stderr).contains("expected a real directory"));
        assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
    }
    let fetch_args = [
        "--json",
        "--offline",
        "--selector",
        &selector,
        "--cache-dir",
        "unused-cache",
        "fetch-artifacts",
        "--artifact",
        "edges",
        graph,
    ];
    let run = || {
        fixture_command(dir.path(), &fetch_args)
            .env("DATAMONGER_STORE", "moved")
            .output()
            .unwrap()
    };
    let fetched = report(run());
    let path = Path::new(fetched["artifacts"][0]["cache_path"].as_str().unwrap());
    assert!(path.starts_with(dir.path().canonicalize().unwrap().join("moved")));
    assert!(!dir.path().join("unused-cache").exists());
    assert!(!store.join(".leases").exists());
    assert!(!dir.path().join("moved/.leases").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let moved = dir.path().join("moved");
        fs::set_permissions(&moved, fs::Permissions::from_mode(0o100)).unwrap();
        let result = run();
        fs::set_permissions(&moved, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(report(result)["dataset_id"], graph);
    }

    // macOS rejects filenames containing invalid UTF-8.
    #[cfg(all(unix, not(target_vendor = "apple")))]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let moved = dir.path().join("moved");
        let non_utf8 = dir.path().join(OsStr::from_bytes(b"store-\xff"));
        fs::rename(&moved, &non_utf8).unwrap();
        let result = fixture_command(dir.path(), &fetch_args[1..])
            .env("DATAMONGER_STORE", &non_utf8)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let result = fixture_command(dir.path(), &fetch_args)
            .env("DATAMONGER_STORE", &non_utf8)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(
            serde_json::from_slice::<Value>(&result.stderr).unwrap()["error"]["category"],
            "cache"
        );
        fs::rename(non_utf8, moved).unwrap();
    }
    fs::write(path, b"corrupt").unwrap();
    let failed = run();
    assert!(!failed.status.success());
    let error: Value = serde_json::from_slice(&failed.stderr).unwrap();
    assert_eq!(error["error"]["category"], "artifact-offline");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("failed size or SHA-256")
    );
}

#[test]
fn bundled_registry_works_offline() {
    let dir = TempDir::new().unwrap();
    let output = command(
        dir.path(),
        &["--offline", "--json", "list", "--source", "uci"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let selector: Value =
        serde_json::from_slice(include_bytes!("../assets/selector.json")).unwrap();
    assert_eq!(value["registry"], selector);
    assert!(
        value["datasets"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["dataset_id"].as_str().unwrap().starts_with("uci:"))
    );

    let list = command(dir.path(), &["--offline", "list", "--source", "uci"]);
    assert!(list.status.success());
    let text = String::from_utf8(list.stdout).unwrap();
    let mut rows = text.lines();
    let header = rows.next().unwrap();
    let title_column = header.find("Title").unwrap();
    assert_eq!(header[..title_column].trim_end(), "Dataset ID");
    for (id, title) in [
        ("uci:iris@1", "Iris"),
        (
            "uci:breast-cancer-wisconsin-diagnostic@1",
            "Breast Cancer Wisconsin (Diagnostic)",
        ),
    ] {
        let row = rows.clone().find(|row| row.starts_with(id)).unwrap();
        assert_eq!(&row[title_column..], title);
    }

    let info = command(dir.path(), &["--offline", "info", "uci:iris"]);
    assert!(info.status.success());
    assert!(info.stderr.is_empty());
    assert!(!info.stdout.contains(&0x1b));
    let detail = String::from_utf8(info.stdout).unwrap();
    assert!(detail.starts_with("uci:iris@1 - Iris\n"));
    assert!(detail.contains("Distribution: upstream-only"));
    assert!(detail.contains("Verification on fetch-artifacts: artifact bytes only"));

    let bad = command(
        dir.path(),
        &["--offline", "--json", "info", "uci:iris@bad/version"],
    );
    assert!(!bad.status.success());
    let error: Value = serde_json::from_slice(&bad.stderr).unwrap();
    assert_eq!(error["error"]["category"], "unknown-dataset");
}

#[test]
fn omitted_source_selects_only_datamonger() {
    let dir = TempDir::new().unwrap();
    let mut index: Value = serde_json::from_slice(FIXTURE_INDEX).unwrap();
    let mut curated = index["datasets"][0].clone();
    curated["source"] = json!("datamonger");
    index["datasets"].as_array_mut().unwrap().push(curated);
    index["defaults"].as_array_mut().unwrap().push(json!({
        "source": "datamonger",
        "name": "mixed_csv",
        "version": "1"
    }));
    let index = serde_json::to_vec(&index).unwrap();
    let selector = fixture_selector(&dir, &index, "https://example.invalid");
    let cache = dir.path().join("cache");
    let registry_dir = cache.join("registries/sha256");
    let object_dir = cache.join("objects/sha256");
    fs::create_dir_all(&registry_dir).unwrap();
    fs::create_dir_all(&object_dir).unwrap();
    fs::write(registry_dir.join(sha256(&index)), index).unwrap();
    fs::write(object_dir.join(sha256(ARTIFACT)), ARTIFACT).unwrap();
    let lookup = |action, reference| {
        command(
            dir.path(),
            &[
                "--offline",
                "--json",
                "--selector",
                &selector,
                "--cache-dir",
                cache.to_str().unwrap(),
                action,
                reference,
            ],
        )
    };

    for (action, reference, expected_id) in [
        ("info", "mixed_csv", "datamonger:mixed_csv@1"),
        ("fetch-artifacts", "mixed_csv@1", "datamonger:mixed_csv@1"),
        ("info", "conformance:mixed_csv", "conformance:mixed_csv@1"),
    ] {
        let output = lookup(action, reference);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["dataset_id"], expected_id);
    }
    for reference in ["mixed_tsv", "mixed_tsv@1", "mixed_csv@2"] {
        let output = lookup("info", reference);
        assert!(!output.status.success());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["error"]["category"], "unknown-dataset");
    }
}

#[test]
fn fetch_tries_next_location_verifies_and_exports_raw_bytes() {
    let dir = TempDir::new().unwrap();
    let (base, task) = server(|base| {
        vec![
            ("", fixture_index(base)),
            ("", b"corrupt".to_vec()),
            ("Content-Encoding: gzip\r\n", {
                let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(ARTIFACT).unwrap();
                encoder.finish().unwrap()
            }),
        ]
    });
    let bytes = fixture_index(&base);
    let selector = fixture_selector(&dir, &bytes, &base);
    let cache = dir.path().join("cache");
    let export = dir.path().join("export");
    let output = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            cache.to_str().unwrap(),
            "--json",
            "fetch-artifacts",
            "conformance:mixed_csv",
            "--output-dir",
            export.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    task.join().unwrap();
    assert!(output.stderr.is_empty());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["verification"], "artifact");
    let output_path = report["artifacts"][0]["output_path"].as_str().unwrap();
    assert_eq!(fs::read(output_path).unwrap(), ARTIFACT);

    let again = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            cache.to_str().unwrap(),
            "--offline",
            "--json",
            "fetch-artifacts",
            "conformance:mixed_csv@1",
        ],
    );
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    let human = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            cache.to_str().unwrap(),
            "--offline",
            "fetch-artifacts",
            "conformance:mixed_csv@1",
        ],
    );
    assert!(human.status.success());
    assert!(human.stderr.is_empty());
    assert!(!human.stdout.contains(&0x1b));
    assert!(
        String::from_utf8(human.stdout)
            .unwrap()
            .contains("conformance:mixed_csv@1 - artifact verified")
    );

    let collision = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            cache.to_str().unwrap(),
            "--offline",
            "--json",
            "fetch-artifacts",
            "conformance:mixed_csv@1",
            "--output-dir",
            export.to_str().unwrap(),
        ],
    );
    assert!(!collision.status.success());
    assert_eq!(fs::read(output_path).unwrap(), ARTIFACT);

    let cache_path = report["artifacts"][0]["cache_path"].as_str().unwrap();
    fs::write(cache_path, b"corrupt").unwrap();
    let invalid = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            cache.to_str().unwrap(),
            "--offline",
            "--json",
            "fetch-artifacts",
            "conformance:mixed_csv@1",
        ],
    );
    assert!(!invalid.status.success());
    let error: Value = serde_json::from_slice(&invalid.stderr).unwrap();
    assert_eq!(error["error"]["category"], "artifact-offline");
    let inventory = command(
        dir.path(),
        &[
            "--cache-dir",
            cache.to_str().unwrap(),
            "--json",
            "cache",
            "list",
        ],
    );
    let listed: Value = serde_json::from_slice(&inventory.stdout).unwrap();
    assert!(
        listed["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["kind"] == "artifact" && entry["valid"] == false)
    );
    let cleaned = command(
        dir.path(),
        &[
            "--cache-dir",
            cache.to_str().unwrap(),
            "--json",
            "cache",
            "clean",
            "--all",
        ],
    );
    assert!(
        cleaned.status.success(),
        "{}",
        String::from_utf8_lossy(&cleaned.stderr)
    );
    assert!(!Path::new(cache_path).exists());
}

#[test]
fn schema_8_graph_fetch_gets_all_artifacts_unless_one_is_selected() {
    let dir = TempDir::new().unwrap();
    fs::create_dir(dir.path().join("empty-store")).unwrap();
    let (base, task) = server(|base| {
        vec![
            ("", graph_index(base)),
            ("", GRAPH_NODES.to_vec()),
            ("", GRAPH_EDGES.to_vec()),
        ]
    });
    let bytes = graph_index(&base);
    let selector = fixture_selector(&dir, &bytes, &base);
    let cache = dir.path().join("cache");
    let fetched = command(
        dir.path(),
        &[
            "--store-dir",
            "empty-store",
            "--selector",
            &selector,
            "--cache-dir",
            cache.to_str().unwrap(),
            "--json",
            "fetch-artifacts",
            "conformance:graph@1",
        ],
    );
    task.join().unwrap();
    assert!(
        fetched.status.success(),
        "{}",
        String::from_utf8_lossy(&fetched.stderr)
    );
    let report: Value = serde_json::from_slice(&fetched.stdout).unwrap();
    assert_eq!(report["artifacts"].as_array().unwrap().len(), 2);
    assert_eq!(
        fs::read_dir(dir.path().join("empty-store"))
            .unwrap()
            .count(),
        0
    );
    let info = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            cache.to_str().unwrap(),
            "--offline",
            "--json",
            "info",
            "conformance:graph@1",
        ],
    );
    assert!(info.status.success());
    let metadata: Value = serde_json::from_slice(&info.stdout).unwrap();
    assert_eq!(metadata["dataset"]["schema_version"], 8);
    assert_eq!(metadata["dataset"]["modality"], "graph");

    let selected = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            cache.to_str().unwrap(),
            "--offline",
            "--json",
            "fetch-artifacts",
            "conformance:graph@1",
            "--artifact",
            "edges",
        ],
    );
    assert!(
        selected.status.success(),
        "{}",
        String::from_utf8_lossy(&selected.stderr)
    );
    let report: Value = serde_json::from_slice(&selected.stdout).unwrap();
    assert_eq!(report["artifacts"].as_array().unwrap().len(), 1);
    assert_eq!(report["artifacts"][0]["name"], "edges");
}

#[test]
fn zip_artifact_exports_the_verified_archive() {
    let dir = TempDir::new().unwrap();
    let archive = include_bytes!("../../../tests/conformance/artifacts/named-members.zip");
    let index = |base: &str| {
        let bytes = include_bytes!("../../../tests/conformance/zip-members.json");
        let mut fixture: Value = serde_json::from_slice(bytes).unwrap();
        for artifact in fixture["manifest"]["artifacts"].as_array_mut().unwrap() {
            artifact["downloads"] =
                json!([{"kind": "upstream", "url": format!("{base}/archive.zip")}]);
        }
        serde_json::to_vec(&json!({
            "schema_version": 11,
            "release": "test-0001",
            "defaults": [],
            "datasets": [fixture["manifest"]],
        }))
        .unwrap()
    };
    let (base, server) = server(|base| vec![("", index(base)), ("", archive.to_vec())]);
    let selector = fixture_selector(&dir, &index(&base), &base);
    let output = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            "cache",
            "--json",
            "fetch-artifacts",
            "conformance:three-provider-splits@1",
            "--artifact",
            "artifact-0",
            "--output-dir",
            "output",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    server.join().unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let exported = report["artifacts"][0]["output_path"].as_str().unwrap();
    assert!(exported.ends_with(".zip"));
    assert_eq!(fs::read(dir.path().join(exported)).unwrap(), archive);
}

#[test]
fn compressed_artifacts_export_the_verified_bytes() {
    let xz: Value =
        serde_json::from_str(include_str!("../../../tests/conformance/xz-artifact.json")).unwrap();
    let tar: Value =
        serde_json::from_str(include_str!("../../../tests/conformance/tar-members.json")).unwrap();
    for (fixture, archive) in [
        (
            &xz,
            &include_bytes!("../../../tests/conformance/artifacts/small.libsvm.xz")[..],
        ),
        (
            &tar["cases"][0],
            &include_bytes!("../../../tests/conformance/artifacts/criteo.tar.xz")[..],
        ),
        (
            &tar["cases"][2],
            &include_bytes!("../../../tests/conformance/artifacts/url.tar.bz2")[..],
        ),
    ] {
        check_compressed_export(fixture, archive);
    }
}

fn check_compressed_export(fixture: &Value, archive: &[u8]) {
    let dir = TempDir::new().unwrap();
    let index = |base: &str| {
        let mut fixture = fixture.clone();
        fixture["manifest"]["artifacts"][0]["downloads"][0]["url"] =
            json!(format!("{base}/small.libsvm.xz"));
        serde_json::to_vec(&json!({
            "schema_version": 13,
            "release": "test-0001",
            "defaults": [],
            "datasets": [fixture["manifest"]],
        }))
        .unwrap()
    };
    let (base, server) = server(|base| vec![("", index(base)), ("", archive.to_vec())]);
    let selector = fixture_selector(&dir, &index(&base), &base);
    let output = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            "cache",
            "--json",
            "fetch-artifacts",
            &format!("conformance:{}@1", fixture["id"].as_str().unwrap()),
            "--output-dir",
            "output",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    server.join().unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let path = report["artifacts"][0]["output_path"].as_str().unwrap();
    assert!(path.ends_with(&format!(
            ".libsvm.{}",
            fixture["manifest"]["artifacts"][0]["compression"]
                .as_str()
                .unwrap()
        )));
    assert_eq!(fs::read(dir.path().join(path)).unwrap(), archive);
}

#[test]
fn schema_13_workspace_fetch_verifies_the_artifact() {
    let dir = TempDir::new().unwrap();
    let artifact = include_bytes!("../../../tests/conformance/artifacts/workspace-arrays.rda");
    let index = |base: &str| {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/conformance/rdata.json")).unwrap();
        let mut dataset = cases["cases"][1]["manifest"].clone();
        dataset["artifacts"][0]["downloads"][0]["url"] = json!(format!("{base}/workspace.rda"));
        serde_json::to_vec(&json!({
            "schema_version": 13,
            "release": "test-0001",
            "datasets": [dataset],
            "defaults": [],
        }))
        .unwrap()
    };
    let (base, server) = server(|base| vec![("", index(base)), ("", artifact.to_vec())]);
    let selector = fixture_selector(&dir, &index(&base), &base);
    let output = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            dir.path().join("cache").to_str().unwrap(),
            "--json",
            "fetch-artifacts",
            "conformance:workspace-arrays@1",
        ],
    );
    server.join().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["artifacts"][0]["sha256"], sha256(artifact));
}

#[test]
fn parquet_fetch_exports_verified_file_bytes() {
    let dir = TempDir::new().unwrap();
    let artifact = include_bytes!("../../../tests/conformance/artifacts/parquet-table.parquet");
    let index = |base: &str| {
        let case: Value =
            serde_json::from_str(include_str!("../../../tests/conformance/parquet.json")).unwrap();
        let mut dataset = case["manifest"].clone();
        dataset["artifacts"][0]["downloads"][0]["url"] = json!(format!("{base}/table.parquet"));
        serde_json::to_vec(&json!({
            "schema_version": 13,
            "release": "test-0001",
            "datasets": [dataset],
            "defaults": [],
        }))
        .unwrap()
    };
    let (base, server) = server(|base| vec![("", index(base)), ("", artifact.to_vec())]);
    let selector = fixture_selector(&dir, &index(&base), &base);
    let output = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            dir.path().join("cache").to_str().unwrap(),
            "--json",
            "fetch-artifacts",
            "conformance:parquet-table@1",
            "--output-dir",
            "data",
        ],
    );
    server.join().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let exported = report["artifacts"][0]["output_path"].as_str().unwrap();
    assert!(exported.ends_with(".parquet"));
    assert_eq!(fs::read(dir.path().join(exported)).unwrap(), artifact);
    assert_eq!(report["artifacts"][0]["sha256"], sha256(artifact));
}

fn conformance_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance")
}

fn conformance_case(file: &str, position: usize) -> Value {
    let path = conformance_path().join(format!("{file}.json"));
    let fixture: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    match fixture.get("cases") {
        Some(cases) => cases[position].clone(),
        None => fixture,
    }
}

fn seed(dir: &Path, namespace: &str, bytes: &[u8]) {
    let parent = dir.join("cache").join(namespace).join("sha256");
    fs::create_dir_all(&parent).unwrap();
    fs::write(parent.join(sha256(bytes)), bytes).unwrap();
}

fn fixture_with_manifest(manifest: Value) -> Value {
    json!({
        "schema_version": manifest["schema_version"],
        "release": "test-0001",
        "defaults": [],
        "datasets": [manifest],
    })
}

fn local_fixture(dir: &TempDir, case: &Value) -> (String, String) {
    for path in case["artifact_paths"].as_object().unwrap().values() {
        let bytes = fs::read(conformance_path().join(path.as_str().unwrap())).unwrap();
        seed(dir.path(), "objects", &bytes);
    }
    let manifest = &case["manifest"];
    let bytes = serde_json::to_vec(&fixture_with_manifest(manifest.clone())).unwrap();
    let selector = fixture_selector(dir, &bytes, "https://example.invalid");
    seed(dir.path(), "registries", &bytes);
    let id = format!(
        "{}:{}@{}",
        manifest["source"].as_str().unwrap(),
        manifest["name"].as_str().unwrap(),
        manifest["version"].as_str().unwrap(),
    );
    (selector, id)
}

fn offline_command(dir: &TempDir, selector: &str, args: &[&str]) -> Output {
    let mut command_args = vec![
        "--offline",
        "--json",
        "--selector",
        selector,
        "--cache-dir",
        "cache",
    ];
    command_args.extend_from_slice(args);
    command(dir.path(), &command_args)
}

fn exported_matrix(path: &Path, name: String) -> datamonger_core::Component {
    use datamonger_core::{Component, Shape, Values};
    let text = fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    assert_eq!(
        lines.next(),
        Some("%%MatrixMarket matrix coordinate real general")
    );
    let dimensions: Vec<usize> = lines
        .next()
        .unwrap()
        .split_whitespace()
        .map(|number| number.parse().unwrap())
        .collect();
    let [rows, columns, entries] = dimensions[..] else {
        panic!("expected matrix dimensions")
    };
    let mut row_offsets = vec![0; rows + 1];
    let mut column_indices = Vec::new();
    let mut values = Vec::new();
    let mut previous_row = 0;
    for line in lines {
        let tokens: Vec<_> = line.split_whitespace().collect();
        let row: usize = tokens[0].parse().unwrap();
        assert!(row >= previous_row && row > 0);
        previous_row = row;
        row_offsets[row] += 1;
        column_indices.push(tokens[1].parse::<u64>().unwrap() - 1);
        values.push(tokens[2].parse().unwrap());
    }
    assert_eq!(values.len(), entries);
    for row in 1..=rows {
        row_offsets[row] += row_offsets[row - 1];
    }
    Component {
        name,
        shape: Shape::Sparse {
            rows: rows as u64,
            columns: columns as u64,
            row_offsets,
            column_indices,
        },
        values: Values::Float64(values),
        valid: Vec::new(),
    }
}

fn exported_digest(root: &Path, metadata: &Value) -> String {
    use std::collections::BTreeMap;

    use datamonger_core::{
        Component, ParquetOptions, Shape, Values, canonical_sha256_version, decode_npy_v1,
        decode_parquet_v1,
    };

    let mut components = Vec::new();
    if let Some(directed) = metadata.get("directed") {
        components.push(Component {
            name: "directed".into(),
            shape: Shape::Vector,
            values: Values::Bool(vec![directed.as_bool().unwrap()]),
            valid: vec![true],
        });
    }
    for part in metadata["parts"].as_array().unwrap() {
        let entries = part["components"].as_array().unwrap();
        let mut files = BTreeMap::new();
        for entry in entries {
            if let Some(column) = entry["column"].as_str() {
                files
                    .entry(entry["file"].as_str().unwrap())
                    .or_insert_with(Vec::new)
                    .push(json!({"name": column, "type": entry["type"]}));
            }
        }
        let mut tables = BTreeMap::new();
        for (path, columns) in files {
            let options =
                ParquetOptions::from_json_str(&json!({"columns": columns}).to_string()).unwrap();
            let file = fs::File::open(root.join(path)).unwrap();
            let decoded = decode_parquet_v1(file, &options, &mut || Ok(())).unwrap();
            for component in decoded {
                tables.insert((path, component.name.clone()), component);
            }
        }
        for entry in entries {
            let file = entry["file"].as_str().unwrap();
            let name = entry["name"].as_str().unwrap().to_owned();
            let component = if let Some(column) = entry["column"].as_str() {
                let mut component = tables.remove(&(file, column.to_owned())).unwrap();
                component.name = name;
                component
            } else if file.ends_with(".npy") {
                let read = |file, name| {
                    decode_npy_v1(fs::File::open(root.join(file)).unwrap(), name, &mut || {
                        Ok(())
                    })
                    .unwrap()
                };
                let mut component = read(file, name);
                if let Some(validity) = entry["validity_file"].as_str() {
                    let validity = read(validity, String::new());
                    assert_eq!(component.shape, validity.shape);
                    let Values::Bool(valid) = validity.values else {
                        panic!("expected boolean validity array")
                    };
                    component.valid = valid;
                }
                component
            } else {
                exported_matrix(&root.join(file), name)
            };
            components.push(component);
        }
    }
    let canonical_form = metadata["canonical_form"]
        .as_u64()
        .unwrap()
        .try_into()
        .unwrap();
    hex::encode(canonical_sha256_version(&components, canonical_form, &mut || Ok(())).unwrap())
}

#[test]
fn decoded_exports_round_trip_registered_values() {
    for (fixture, position) in [
        ("xlsx", 0),
        ("parquet", 0),
        ("geo-table", 0),
        ("geo-table", 1),
        ("literal-tabs", 0),
        ("named-splits", 0),
        ("named-splits", 1),
        ("row-range-splits", 0),
        ("sparse-row-range-splits", 0),
        ("zip-members", 0),
        ("tar-members", 0),
        ("tar-members", 2),
        ("xz-artifact", 0),
        ("libsvm-multilabel", 0),
        ("svmlight-ranking", 0),
        ("sparse-label-join", 0),
        ("sparse-arff", 0),
        ("npy", 0),
        ("npy", 1),
        ("hdf5", 0),
        ("dense-text-splits", 0),
    ] {
        let dir = TempDir::new().unwrap();
        let case = conformance_case(fixture, position);
        let (selector, id) = local_fixture(&dir, &case);
        let result = report(offline_command(
            &dir,
            &selector,
            &["fetch", &id, "--output-dir", "out"],
        ));
        let root = dir.path().join("out");
        let metadata: Value =
            serde_json::from_slice(&fs::read(root.join("dataset.json")).unwrap()).unwrap();
        let mut reported = result.as_object().unwrap().clone();
        assert_eq!(reported.remove("destination"), Some(json!("out")));
        assert_eq!(metadata, json!(reported));
        assert_eq!(metadata["dataset_id"], id);
        assert_eq!(metadata["verification"], "decoded");
        assert_eq!(
            metadata["canonical_form"],
            case["manifest"]["representation"]["expect"]["verification"][0]["canonical_form"]
        );
        assert_eq!(
            metadata["canonical_digest"],
            case["manifest"]["representation"]["expect"]["verification"][0]["digest"]
        );
        assert_eq!(
            exported_digest(&root, &metadata),
            metadata["canonical_digest"],
            "{fixture}[{position}]"
        );
    }
}

#[test]
fn graph_exports_round_trip_registered_values() {
    for (position, directed, files) in [
        (0, false, &["edges.parquet", "nodes.parquet"][..]),
        (
            1,
            false,
            &["hyperedges.parquet", "incidences.parquet", "nodes.parquet"],
        ),
        (
            2,
            true,
            &["hyperedges.parquet", "incidences.parquet", "nodes.parquet"],
        ),
        (
            3,
            false,
            &["hyperedges.parquet", "incidences.parquet", "nodes.parquet"],
        ),
    ] {
        let dir = TempDir::new().unwrap();
        let case = conformance_case("graphs", position);
        let (selector, id) = local_fixture(&dir, &case);
        let mut previous = None;
        for format in ["auto", "parquet"] {
            let result = report(offline_command(
                &dir,
                &selector,
                &["fetch", &id, "--format", format, "--output-dir", format],
            ));
            let root = dir.path().join(format);
            let metadata: Value =
                serde_json::from_slice(&fs::read(root.join("dataset.json")).unwrap()).unwrap();
            let mut reported = result.as_object().unwrap().clone();
            assert_eq!(reported.remove("destination"), Some(json!(format)));
            assert_eq!(metadata, json!(reported));
            assert_eq!(metadata["directed"], directed);
            assert_eq!(metadata["canonical_form"], 1);
            assert_eq!(metadata["verification"], "decoded");
            let digest = &case["manifest"]["representation"]["expect"]["verification"][0]["digest"];
            assert_eq!(metadata["canonical_digest"], *digest);
            assert_eq!(exported_digest(&root, &metadata), digest.as_str().unwrap());
            let mut actual_files: Vec<_> = fs::read_dir(&root)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .filter(|file| file != "dataset.json")
                .collect();
            actual_files.sort();
            assert_eq!(actual_files, files);
            let parts = metadata["parts"].as_array().unwrap();
            assert_eq!(parts.len(), 1);
            assert!(parts[0]["split"].is_null());
            for entry in parts[0]["components"].as_array().unwrap() {
                let (table, column) = entry["name"].as_str().unwrap().split_once('/').unwrap();
                assert_eq!(entry["file"], format!("{table}.parquet"));
                assert_eq!(entry["column"], column);
            }
            if let Some(previous) = previous {
                assert_eq!(metadata, previous);
            }
            previous = Some(metadata);
        }
    }
}

#[test]
fn graph_exports_preserve_optional_edge_columns_with_or_without_rows() {
    use datamonger_core::{Component, Shape, Values, canonical_sha256_version};

    for rows in [0, 1] {
        let dir = TempDir::new().unwrap();
        let mut case = conformance_case("graphs", 0);
        let manifest = &mut case["manifest"];
        let mut edges = b"source,target,id,edge/label\n".to_vec();
        if rows != 0 {
            edges.extend_from_slice(b"7,9007199254740993,edge-1,NA\n");
        }
        let artifact = manifest["artifacts"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|artifact| artifact["name"] == "edges")
            .unwrap();
        artifact["sha256"] = json!(sha256(&edges));
        artifact["size"] = json!(edges.len());
        let representation = &mut manifest["representation"];
        representation["options"]["edges"]["missing_values"] = json!(["NA"]);
        representation["options"]["edges"]["columns"]
            .as_array_mut()
            .unwrap()
            .extend([
                json!({"name": "id", "type": "string"}),
                json!({"name": "edge/label", "type": "string"}),
            ]);
        let mut components = vec![
            ("directed", Values::Bool(vec![false]), vec![true]),
            (
                "nodes/id",
                Values::Int64(vec![9007199254740993, 7]),
                vec![true; 2],
            ),
            (
                "edges/source",
                Values::Int64(vec![7; rows]),
                vec![true; rows],
            ),
            (
                "edges/target",
                Values::Int64(vec![9007199254740993; rows]),
                vec![true; rows],
            ),
            (
                "edges/id",
                Values::String(vec!["edge-1".into(); rows]),
                vec![true; rows],
            ),
            (
                "edges/edge/label",
                Values::String(vec![String::new(); rows]),
                vec![false; rows],
            ),
        ]
        .into_iter()
        .map(|(name, values, valid)| Component {
            name: name.into(),
            shape: Shape::Vector,
            values,
            valid,
        })
        .collect::<Vec<_>>();
        let digest = hex::encode(canonical_sha256_version(&components, 1, &mut || Ok(())).unwrap());
        let expect = &mut representation["expect"];
        expect["verification"][0]["digest"] = json!(digest);
        let expected = expect["components"].as_array_mut().unwrap();
        for component in &mut expected[2..] {
            component["length"] = json!(rows);
        }
        expected.extend(components.drain(4..).map(|component| {
            json!({"name": component.name, "kind": "vector", "type": "string", "length": rows})
        }));
        case["artifact_paths"]
            .as_object_mut()
            .unwrap()
            .remove("edges");
        seed(dir.path(), "objects", &edges);
        let (selector, id) = local_fixture(&dir, &case);
        let result = report(offline_command(
            &dir,
            &selector,
            &["fetch", &id, "--output-dir", "out"],
        ));
        assert_eq!(result["parts"][0]["components"][4]["column"], "edge/label");
        assert_eq!(exported_digest(&dir.path().join("out"), &result), digest);
    }
}

#[test]
fn decoded_libsvm_split_preserves_legacy_component_names() {
    let dir = TempDir::new().unwrap();
    let index: Value = serde_json::from_slice(include_bytes!(
        "../../../tests/registry/releases/test-0002/index.json"
    ))
    .unwrap();
    let manifest = index["datasets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|dataset| dataset["name"] == "small_libsvm_split")
        .unwrap();
    let (selector, id) = local_fixture(
        &dir,
        &json!({
            "manifest": manifest,
            "artifact_paths": {
                "training-data": "artifacts/small.libsvm",
                "testing-data": "artifacts/small-test.svmlight"
            }
        }),
    );
    let args = ["fetch", &id, "--output-dir", "out"];
    assert_eq!(
        error_category(offline_command(
            &dir,
            &selector,
            &[&args[..], &["--format", "csv"]].concat()
        )),
        "output"
    );
    assert!(!dir.path().join("out").exists());

    let result = report(offline_command(&dir, &selector, &args));
    assert_eq!(
        result["parts"][0]["components"][0]["name"],
        "train_features"
    );
    assert_eq!(
        result["parts"][0]["components"][0]["file"],
        "train/features.mtx"
    );
    assert_eq!(
        result["parts"][1]["components"][1]["file"],
        "test/response.parquet"
    );
    assert_eq!(
        exported_digest(&dir.path().join("out"), &result),
        result["canonical_digest"]
    );
}

#[test]
fn decoded_table_fetch_from_staged_store_and_csv_projection() {
    let dir = TempDir::new().unwrap();
    let index = serde_json::from_slice::<Value>(FIXTURE_INDEX).unwrap();
    let selector = fixture_selector(&dir, FIXTURE_INDEX, "https://example.invalid");
    seed(dir.path(), "registries", FIXTURE_INDEX);
    seed(dir.path(), "objects", ARTIFACT);
    let id = "conformance:mixed_csv@1";
    report(offline_command(
        &dir,
        &selector,
        &["stage", "--into", "store", id],
    ));
    fs::remove_dir_all(dir.path().join("cache")).unwrap();
    let args = ["--store-dir", "store", "fetch", id, "--output-dir"];
    let run = |destination, format| {
        let mut args = args.to_vec();
        args.extend([destination, "--format", format]);
        report(offline_command(&dir, &selector, &args))
    };
    let result = run("tables/parquet", "parquet");
    let digest = &index["datasets"][0]["representation"]["expect"]["verification"][0]["digest"];
    assert_eq!(
        exported_digest(&dir.path().join("tables/parquet"), &result),
        *digest
    );

    let result = run("tables/csv", "csv");
    assert_eq!(result["canonical_digest"], *digest);
    let csv = fs::read_to_string(dir.path().join("tables/csv/data.csv")).unwrap();
    assert!(csv.contains("1.5,1,alpha,true\n"));
    assert!(csv.contains("-0,,\"quoted, value\",false\n"));
    assert!(csv.contains(",3,\"says \"\"hello\"\"\",\n"));
}

fn error_category(output: Output) -> Value {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let json: Value = serde_json::from_slice(&output.stderr).unwrap();
    json["error"]["category"].clone()
}

#[test]
fn decoded_fetch_checks_shapes_digests_and_revoked_records_before_export() {
    let dir = TempDir::new().unwrap();
    let mut index: Value = serde_json::from_slice(FIXTURE_INDEX).unwrap();
    let dataset = &index["datasets"][0];
    let identity = json!({"source": dataset["source"], "name": dataset["name"], "version": dataset["version"]});
    let good = dataset["representation"]["expect"]["verification"][0].clone();
    let mut bad = good.clone();
    bad["digest"] = json!("0".repeat(64));
    let attempt = |index: &Value| {
        let bytes = serde_json::to_vec(index).unwrap();
        let selector = fixture_selector(&dir, &bytes, "https://example.invalid");
        seed(dir.path(), "registries", &bytes);
        offline_command(
            &dir,
            &selector,
            &["fetch", "conformance:mixed_csv@1", "--output-dir", "out"],
        )
    };

    index["datasets"][0]["representation"]["expect"]["verification"] = json!([bad]);
    seed(dir.path(), "objects", ARTIFACT);
    assert_eq!(error_category(attempt(&index)), "decoded-integrity");
    assert!(!dir.path().join("out").exists());

    index["datasets"][0]["representation"]["expect"]["verification"] = json!([good, bad]);
    index["errata"] = json!([{
        "schema_version": 1,
        "id": "test-canonical-digest",
        "release": "test-0001",
        "dataset": identity,
        "target": {"kind": "verification", "canonical_form": 1, "algorithm": "sha256"},
        "original": bad,
        "replacement": good,
        "reason": "Correct the expected digest.",
        "approval": {"maintainer": "test", "approved_at": "2026-09-01"}
    }]);

    index["datasets"][0]["representation"]["expect"]["components"][0]["length"] = json!(4);
    assert_eq!(error_category(attempt(&index)), "decoded-integrity");
    assert!(!dir.path().join("out").exists());
    index["datasets"][0]["representation"]["expect"]["components"][0]["length"] = json!(5);
    assert_eq!(report(attempt(&index))["canonical_digest"], good["digest"]);
    assert_eq!(error_category(attempt(&index)), "output");
}

#[test]
fn decoded_fetch_checks_artifact_integrity_and_rejects_unsupported_exports() {
    let dir = TempDir::new().unwrap();
    let (base, task) = server(|base| {
        let mut index: Value = serde_json::from_slice(&fixture_index(base)).unwrap();
        index["datasets"][0]["artifacts"][0]["downloads"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        vec![
            ("", serde_json::to_vec(&index).unwrap()),
            ("", b"invalid".to_vec()),
        ]
    });
    let mut index: Value = serde_json::from_slice(&fixture_index(&base)).unwrap();
    index["datasets"][0]["artifacts"][0]["downloads"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    let selector = fixture_selector(&dir, &serde_json::to_vec(&index).unwrap(), &base);
    let output = command(
        dir.path(),
        &[
            "--selector",
            &selector,
            "--cache-dir",
            "cache",
            "--json",
            "fetch",
            "conformance:mixed_csv@1",
            "--output-dir",
            "out",
        ],
    );
    assert_eq!(error_category(output), "artifact-integrity");
    task.join().unwrap();
    assert!(!dir.path().join("out").exists());

    let (selector, id) = local_fixture(&dir, &conformance_case("rdata", 1));
    assert_eq!(
        error_category(offline_command(
            &dir,
            &selector,
            &["fetch", &id, "--output-dir", "out"]
        )),
        "unsupported-decoder"
    );
    assert!(!dir.path().join("out").exists());
}

#[test]
fn graph_fetch_rejects_csv_and_invalid_topology_before_export() {
    let dir = TempDir::new().unwrap();
    let mut case = conformance_case("graphs", 0);
    let bytes = b"source,target\n7,8\n";
    let artifact = case["manifest"]["artifacts"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|artifact| artifact["name"] == "edges")
        .unwrap();
    artifact["sha256"] = json!(sha256(bytes));
    artifact["size"] = json!(bytes.len());
    case["artifact_paths"]
        .as_object_mut()
        .unwrap()
        .remove("edges");
    let (selector, id) = local_fixture(&dir, &case);
    let output = offline_command(
        &dir,
        &selector,
        &["fetch", &id, "--format", "csv", "--output-dir", "out"],
    );
    assert_eq!(error_category(output), "output");
    assert!(!dir.path().join("out").exists());

    seed(dir.path(), "objects", bytes);
    let output = offline_command(&dir, &selector, &["fetch", &id, "--output-dir", "out"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown entity ID"));
    assert_eq!(error_category(output), "decode");
    assert!(!dir.path().join("out").exists());
}
