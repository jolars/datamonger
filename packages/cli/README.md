# Datamonger CLI

The standalone Rust CLI retrieves registered artifact bytes without requiring
Python. It verifies the selected registry index and each artifact's registered
size and SHA-256. It does not decode data or verify canonical logical values.

Install the CLI from crates.io:

```sh
cargo install datamonger --locked
```

To build from source, run `cargo build --release --locked` from this directory,
then install the workspace's `../../target/release/datamonger` on your `PATH`.
Tagged releases use `dist` to provide archives and SHA-256 checksums for x64
Linux (static musl), x64 and ARM64 macOS, and x64 and ARM64 Windows in [GitHub
Releases](https://github.com/jolars/datamonger/releases).

The CLI bundles a stable registry index. Listing and inspecting that registry
work offline:

```sh
datamonger list --source uci
datamonger info uci:iris
datamonger registry show
```

`fetch` retrieves every artifact in a dataset by default. Select one with
`--artifact`. Files come from the artifact store or private cache.
`--output-dir` also exports verified raw bytes under
`SOURCE/NAME/VERSION/ARTIFACT.FORMAT`. The CLI preserves an artifact's
registered compression. It refuses to overwrite an existing export.

On an interactive terminal, progress on stderr shows downloads, cache checks,
verification, and exports. Human-readable output uses color on terminal streams.
Set `NO_COLOR` for monochrome progress and output. Redirected stderr,
`TERM=dumb`, and `--json` suppress progress.

```sh
datamonger fetch libsvm:dna_scale --output-dir ./data
datamonger fetch libsvm:dna_scale --artifact train --json
datamonger --offline fetch uci:iris
datamonger cache list
datamonger cache clean --dataset uci:iris@1
```

Use `--json` for structured command results; errors are JSON on stderr. Use
`--cache-dir` to move the CLI cache. The CLI never reads another client's cache.

To pin a different registry, place a strong selector at
`.datamonger/selector.json` in a project directory or pass `--selector PATH`.
Project selectors are found from the current directory upward. Resolution
through the HTTPS catalog is explicit:

```sh
datamonger registry resolve 1.1.0 --output .datamonger/selector.json
datamonger --selector .datamonger/selector.json list
```

A selector fixes an index by SHA-256. Treat a selector obtained through an
untrusted channel as untrusted; the checksum alone does not authenticate its
publisher. For every command and option, see the [command-line
reference](https://datamonger.dev/cli-reference).

## Portable artifact stores

Stage versioned dataset inputs on a connected machine using the project's pinned
registry selector.

```sh
datamonger --selector .datamonger/selector.json stage \
  --into /project/benchmark-data uci:iris@1 libsvm:dna_scale@1
```

Staging saves the exact registry index and the raw files required to decode the
requested datasets. To stage only named raw files, pass one dataset and repeat
`--artifact` for each file. Run `stage` again to add inputs to the same store.
With `--offline`, staging can reuse verified files from another store or the CLI
cache without contacting upstream.

```sh
datamonger --offline --store-dir /project/benchmark-data stage \
  --into image-data uci:iris@1
```

Use `--store-dir` or set `DATAMONGER_STORE` to read from a store. The explicit
flag takes precedence. Store reads work from read-only storage. Missing files
can come from the private cache or from the registered URLs if networking is
allowed. In JSON fetch results, `cache_path` gives the path to the verified
file, including when it lives in the store.

### Apptainer

Add these sections to the definition file for an image with your benchmark code
and dependencies. [Apptainer definition file
guide](https://apptainer.org/docs/user/latest/definition_files.html)

```text
%files
    image-data /opt/experiment/data
    .datamonger /opt/experiment/.datamonger

%environment
    export DATAMONGER_STORE=/opt/experiment/data
```

Run the benchmark from the project directory inside the image so it finds the
pinned selector, or pass the selector explicitly. Exercise the actual
data-loading calls offline with an empty private cache before submitting jobs.
See the [R example](../r/README.md#portable-artifact-stores).

## Man pages and shell completions

The platform archives on [GitHub
Releases](https://github.com/jolars/datamonger/releases) contain `man/` and
`completions/` directories. In a source checkout,
`cargo build --locked -p datamonger` writes those directories under
`packages/cli/target/`.

From the extracted archive or `packages/cli/target/`, open the main man page or
a command's man page.

```sh
man ./man/datamonger.1
man ./man/datamonger-registry-resolve.1
```

Load the script for your shell from the same directory.

  | Shell      | Command                                                                 |
  | ---------- | ----------------------------------------------------------------------- |
  | Bash       | `source ./completions/datamonger.bash`                                  |
  | Fish       | `source ./completions/datamonger.fish`                                  |
  | Zsh        | `autoload -Uz compinit && compinit && source ./completions/_datamonger` |
  | PowerShell | `. ./completions/_datamonger.ps1`                                       |

The `completions/` directory also contains `datamonger.elv` for Elvish.
