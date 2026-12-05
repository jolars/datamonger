use std::{fs, path::Path};

#[test]
fn build_generates_shell_completions() {
    let completions = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/completions");
    for (filename, option) in [
        ("datamonger.bash", "--catalog-url"),
        ("datamonger.elv", "cand --catalog-url"),
        ("datamonger.fish", "-l catalog-url"),
        ("_datamonger.ps1", "'--catalog-url'"),
        ("_datamonger", "--catalog-url="),
    ] {
        let script = fs::read_to_string(completions.join(filename)).unwrap();
        assert!(script.contains(option), "{filename}: missing {option}");
    }
}

#[test]
fn build_generates_manpages() {
    let man = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/man");
    let main = fs::read_to_string(man.join("datamonger.1")).unwrap();
    assert!(main.contains(r"datamonger\-registry(1)"));
    let registry = fs::read_to_string(man.join("datamonger-registry.1")).unwrap();
    assert!(registry.contains(r"datamonger\-registry\-resolve(1)"));
    let resolve = fs::read_to_string(man.join("datamonger-registry-resolve.1")).unwrap();
    assert!(resolve.contains(r"\fBdatamonger registry resolve\fR"));
    assert!(resolve.contains(r"\-\-catalog\-url\fR \fI<CATALOG_URL>\fR"));
    assert!(!man.join("datamonger-help.1").exists());
    assert!(!man.join("datamonger-registry-help.1").exists());
}
