use std::{fs, io, path::Path};

use clap::CommandFactory;
use clap_complete::{Shell, generate_to};
use clap_mangen::Man;

#[allow(dead_code)] // Only the command definitions are needed by the build.
#[path = "src/cli.rs"]
mod cli;

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/cli.rs");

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

fn write_manpages(command: clap::Command, directory: &Path) -> io::Result<()> {
    for subcommand in command.get_subcommands().filter(|cmd| !cmd.is_hide_set()) {
        write_manpages(subcommand.clone(), directory)?;
    }
    Man::new(command)
        .source(concat!("datamonger ", env!("CARGO_PKG_VERSION")))
        .generate_to(directory)?;
    Ok(())
}
