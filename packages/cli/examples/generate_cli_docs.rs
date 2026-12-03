use std::io::{self, Write};

// Share the parser without exposing an API or linking documentation tools into the CLI.
#[allow(dead_code)]
#[path = "../src/cli.rs"]
mod cli;

fn main() -> io::Result<()> {
    let options = clapdown::Options::new()
        .flavor(clapdown::Flavor::Pandoc)
        .metadata(false)
        .title("Command-line reference");
    let markdown = clapdown::render_from::<cli::Cli>(&options);
    io::stdout().lock().write_all(markdown.as_bytes())
}
