fn main() {
    println!("cargo:rustc-check-cfg=cfg(local_core_v2)");
    println!("cargo:rustc-check-cfg=cfg(sparse_label_join)");
    println!("cargo:rustc-check-cfg=cfg(zip_members)");
    println!("cargo:rustc-check-cfg=cfg(rds)");
    println!("cargo:rustc-check-cfg=cfg(rdata)");
    println!("cargo:rustc-check-cfg=cfg(xlsx)");
    println!("cargo:rustc-check-cfg=cfg(parquet)");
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
    let core_version = lockfile.split("[[package]]").find_map(|package| {
        let mut lines = package.trim_start().lines();
        if lines.next()? != "name = \"datamonger-core\"" {
            return None;
        }
        lines
            .next()?
            .strip_prefix("version = \"")?
            .strip_suffix('"')
    });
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
        println!("cargo:rustc-cfg=parquet");
        println!("cargo:rustc-cfg=xlsx");
        println!("cargo:rustc-cfg=rds");
    }
    if local_core || published_support(8) {
        println!("cargo:rustc-cfg=rdata");
    }
    if local_core || published_support(6) {
        println!("cargo:rustc-cfg=zip_members");
    }
}
