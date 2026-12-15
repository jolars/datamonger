use std::{env, fs, io, path::Path, path::PathBuf};

use clap::CommandFactory;
use clap_complete::{Shell, generate_to};
use clap_mangen::Man;

#[allow(dead_code)] // Only the command definitions are needed by the build.
#[path = "src/cli.rs"]
mod cli;

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/cli.rs");
    println!("cargo:rerun-if-changed=assets");
    write_bundled_artifacts()?;

    let completions = Path::new("target/completions");
    fs::create_dir_all(completions)?;
    let mut command = cli::Cli::command();
    let name = command.get_name().to_owned();
    for shell in [
        Shell::Bash,
        Shell::Fish,
        Shell::Zsh,
        Shell::PowerShell,
        Shell::Elvish,
    ] {
        generate_to(shell, &mut command, &name, completions)?;
    }

    let man = Path::new("target/man");
    // Drop old pages so removed commands cannot linger in release archives.
    match fs::remove_dir_all(man) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::create_dir_all(man)?;
    let mut command = cli::Cli::command().disable_help_subcommand(true);
    command.build();
    write_manpages(command, man)
}

fn write_bundled_artifacts() -> io::Result<()> {
    let directory = Path::new("assets/store-v1/artifacts/sha256");
    let mut paths = match fs::read_dir(directory) {
        Ok(entries) => entries
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<Vec<_>>>()?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    paths.sort_unstable();
    let mut artifacts = String::from("&[\n");
    for path in paths {
        let digest = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| {
                name.len() == 64
                    && name
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            })
            .ok_or_else(|| {
                io::Error::other(format!("invalid artifact path: {}", path.display()))
            })?;
        artifacts.push_str(&format!(
            "    ({digest:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/assets/store-v1/artifacts/sha256/{digest}\"))),\n"
        ));
    }
    artifacts.push_str("]\n");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo provides OUT_DIR"));
    fs::write(output.join("bundled_artifacts.rs"), artifacts)
}

fn write_manpages(command: clap::Command, directory: &Path) -> io::Result<()> {
    for subcommand in command.get_subcommands().filter(|cmd| !cmd.is_hide_set()) {
        write_manpages(subcommand.clone(), directory)?;
    }
    Man::new(command)
        .source(concat!("datamonger ", env!("CARGO_PKG_VERSION")))
        .generate_to(directory)?;
    Ok(())
}
