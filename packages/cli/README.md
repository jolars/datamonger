# Datamonger CLI

The standalone Rust CLI downloads research datasets and exports decoded tables
and sparse matrices, as well as dense arrays. It checks the registry index and
source files by SHA-256, then checks the decoded dataset against its registered
canonical digest.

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

Releases that bundle Seeds can export the table on the first fetch with
`datamonger fetch datamonger:charytanowicz2010@1 --output-dir ./seeds --offline`.
The bundled CSV contains the UCI Seeds measurements from Charytanowicz et al.
(2010). Datamonger added a CSV header and preserved every value and row. The
data retain their [CC BY 4.0 license](https://creativecommons.org/licenses/by/4.0/).
[UCI Seeds citation](https://doi.org/10.24432/C5H30K)

`fetch` writes the decoded dataset to a new directory. Tables use Parquet by
default. Sparse matrices use Matrix Market (`.mtx`) and their response vectors
and other row-aligned fields use Parquet. Named splits have separate
directories. Use `--format csv` for table datasets when you need text files. CSV
readers infer column types and interpret empty fields according to their own
settings.

Graphs use `nodes.parquet` and `edges.parquet`. Hypergraphs use
`nodes.parquet`, `hyperedges.parquet`, and `incidences.parquet`. The tables
preserve IDs, attributes, and the order of nodes, edges, and incidences.
Incidences in directed hypergraphs include a `direction` column. Use
`--format auto` or `--format parquet` for either layout.

The top-level `directed` boolean in `dataset.json` and the JSON report gives
the graph's directedness. To reconstruct the canonical components, start with
a length-one boolean vector named `directed`, then read the table columns in
the order listed in `dataset.json` using their canonical component names.

Dense-text, NumPy, and HDF5 datasets use one `.npy` file per component,
including vectors. The files retain the decoded type and shape in row-major
order. Use the component names in `dataset.json` to find their files. When a
component has missing values, `validity_file` points to a boolean `.npy` file of
the same shape. A value of `true` means the corresponding element is valid. When
the field is absent, every element is valid.

Each export includes `dataset.json` with the dataset version, registry and
canonical digests, task roles, and the paths and columns for decoded components.
Use `fetch-artifacts` to retrieve files for datasets outside the CLI's decoded
coverage, including R workspaces.

`fetch-artifacts` retrieves every registered file by default. Select one with
`--artifact`. Use `--output-dir` to copy verified bytes under
`SOURCE/NAME/VERSION/ARTIFACT.FORMAT` with their registered compression. Scripts
using the previous CLI's raw `fetch` can change the command to `fetch-artifacts`
and keep their flags and JSON report parsing.

On an interactive terminal, progress on stderr shows downloads, cache checks,
verification, and exports. Human-readable output uses color on terminal streams.
Set `NO_COLOR` for monochrome progress and output. Redirected stderr,
`TERM=dumb`, and `--json` suppress progress.

```sh
datamonger fetch libsvm:dna_scale --output-dir ./data
datamonger fetch-artifacts libsvm:dna_scale --artifact train --json
datamonger --offline fetch uci:iris --output-dir ./iris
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
allowed. In JSON `fetch-artifacts` results, `cache_path` gives the path to the
verified file, including when it lives in the store.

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
