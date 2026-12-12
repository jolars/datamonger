fn main() {
    println!("cargo:rustc-check-cfg=cfg(local_core_v2)");
    println!("cargo:rustc-check-cfg=cfg(sparse_label_join)");
    println!("cargo:rustc-check-cfg=cfg(zip_members)");
    println!("cargo:rustc-check-cfg=cfg(xz_artifacts)");
    println!("cargo:rustc-check-cfg=cfg(npy)");
    println!("cargo:rustc-check-cfg=cfg(hdf5)");
    println!("cargo:rustc-check-cfg=cfg(ahorn)");
    println!("cargo:rustc-check-cfg=cfg(rds)");
    println!("cargo:rustc-check-cfg=cfg(rdata)");
    println!("cargo:rustc-check-cfg=cfg(xlsx)");
    println!("cargo:rustc-check-cfg=cfg(parquet)");
    println!("cargo:rustc-check-cfg=cfg(geo_table)");
    println!("cargo:rustc-check-cfg=cfg(delimited_v4)");
    println!("cargo:rustc-check-cfg=cfg(sparse_arff)");
    println!("cargo:rustc-check-cfg=cfg(dense_text_splits)");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-env-changed=DM_R_CORE_PATH");
    // The published vendor archive predates v2; local core tests exercise the new API.
    let local_core = std::env::var_os("DM_R_CORE_PATH").is_some();
    if local_core {
        println!("cargo:rustc-cfg=local_core_v2");
        println!("cargo:rustc-cfg=sparse_label_join");
    }
    // ZIP support first ships in the next minor core release.
    let lockfile = std::fs::read_to_string("Cargo.lock").expect("read R adapter Cargo.lock");
    let core_package = lockfile
        .split("[[package]]")
        .map(str::trim_start)
        .find(|package| package.lines().next() == Some("name = \"datamonger-core\""));
    let core_version = core_package.and_then(|package| {
        package
            .lines()
            .nth(1)?
            .strip_prefix("version = \"")?
            .strip_suffix('"')
    });
    // The core adds liblzma with XZ support. Check the locked dependency so
    // a release made before XZ lands still builds with the adapter.
    let published_xz = core_package.is_some_and(|package| {
        package
            .lines()
            .map(str::trim)
            .any(|line| line == "\"liblzma\"," || line.starts_with("\"liblzma "))
    });
    if local_core || published_xz {
        println!("cargo:rustc-cfg=xz_artifacts");
    }
    let published_hdf5 = core_package.is_some_and(|package| {
        package
            .lines()
            .map(str::trim)
            .any(|line| line == "\"hdf5-reader\"," || line.starts_with("\"hdf5-reader "))
    });
    if local_core || published_hdf5 {
        println!("cargo:rustc-cfg=hdf5");
    }
    let published_support = |minimum| {
        core_version.is_some_and(|version| {
            let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
            match (parts.next().flatten(), parts.next().flatten()) {
                (Some(0), Some(minor)) => minor >= minimum,
                (Some(1..), Some(_)) => true,
                _ => false,
            }
        })
    };
    if local_core || published_support(7) {
        println!("cargo:rustc-cfg=npy");
        println!("cargo:rustc-cfg=ahorn");
        println!("cargo:rustc-cfg=delimited_v4");
        println!("cargo:rustc-cfg=parquet");
        println!("cargo:rustc-cfg=geo_table");
        println!("cargo:rustc-cfg=xlsx");
        println!("cargo:rustc-cfg=rds");
    }
    if local_core || published_support(9) {
        println!("cargo:rustc-cfg=dense_text_splits");
    }
    if local_core || published_support(8) {
        println!("cargo:rustc-cfg=rdata");
        println!("cargo:rustc-cfg=sparse_arff");
    }
    if local_core || published_support(6) {
        println!("cargo:rustc-cfg=zip_members");
    }
}
