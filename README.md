# Datamonger <img src="https://raw.githubusercontent.com/jolars/datamonger/refs/heads/main/assets/logo.png" align="right" width="139" alt="A datamonger carrying a box of data" />

[![CI](https://github.com/jolars/datamonger/actions/workflows/ci.yml/badge.svg)](https://github.com/jolars/datamonger/actions/workflows/ci.yml)
[![PyPI](https://img.shields.io/pypi/v/datamonger.svg?logo=python)](https://pypi.org/project/datamonger/)
[![CRAN](https://img.shields.io/cran/v/datamonger)](https://cran.r-project.org/package=datamonger)
[![DOI](https://img.shields.io/badge/DOI-10.5281%2Fzenodo.23692468-blue)](https://doi.org/10.5281/zenodo.23692468)

Datamonger retrieves public research datasets in Python, R, and Julia. It
downloads and caches dataset files, returns native data frames and sparse
matrices, and verifies that each client decodes the same values. A standalone
CLI exports verified tables, sparse matrices, and dense arrays for use with
other tools.

Each dataset has a versioned record describing its source, format, provenance,
license, and citations. You can pin the registry and dataset version to keep an
analysis reproducible. An uncached download depends on the availability of its
registered sources.

## Installation

### Python

Install from PyPI with Python 3.11 or newer.

```sh
python -m pip install datamonger
```

### R

Install from CRAN.

```r
install.packages("datamonger")
```

Source installation requires Cargo, Rust 1.82 or newer, and xz. See the [R
package guide](packages/r/README.md) for platform requirements.

### Julia

Install from the General registry with Julia 1.10 or newer.

```julia
using Pkg
Pkg.add("Datamonger")
```

### CLI

On Linux and macOS, install the prebuilt CLI with:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://datamonger.dev/install | sh
```

On Windows x64 or ARM64, install from PowerShell and open a new terminal to use
`datamonger`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://datamonger.dev/install.ps1 | iex"
```

Download a prebuilt binary from [GitHub
releases](https://github.com/jolars/datamonger/releases), or install from
crates.io with Rust 1.89 or newer:

```sh
cargo install datamonger --locked
```

To install from GitHub:

```sh
cargo install --locked --git https://github.com/jolars/datamonger datamonger
```

## Usage

Load datasets by their `source:name` references.

```python
from datamonger import fetch_data

iris = fetch_data("uci:iris")
heart = fetch_data("libsvm:heart_scale")
```

For curated datasets, you can drop the `datamonger:` prefix. For example,
`fetch_data("kohavi1996")` selects `datamonger:kohavi1996`.

The same calls work in R:

```r
library(datamonger)

iris <- fetch_data("uci:iris")
heart <- fetch_data("libsvm:heart_scale")
```

And in Julia:

```julia
using Datamonger

iris = fetch_data("uci:iris")
heart = fetch_data("libsvm:heart_scale")
```

Delimited text, XLSX, and Parquet tables return data frames. LIBSVM and numeric
sparse ARFF datasets return sparse features and a response vector. Datasets with
training and test splits keep the two parts separate. Datamonger downloads files
on first use and keeps them in a verified local cache. Offline mode lets you
reuse cached datasets without network access.

Use `list_data()` to browse the registry, `data_info()` to inspect a dataset's
metadata, and `cite_data()` to retrieve its citations without downloading data:

```python
from datamonger import cite_data, data_info, list_data

datasets = list_data()
info = data_info("uci:iris")
print(cite_data("uci:iris"))
```

Use the CLI to browse the registry and fetch a verified Parquet table:

```sh
datamonger list --source uci
datamonger info uci:iris
datamonger info kohavi1996
datamonger fetch uci:iris --output-dir ./data
```

The CLI writes the decoded table and its verification metadata to a new
directory. Use `datamonger fetch-artifacts uci:iris` to retrieve the source file
in its registered format.

## Reproducibility

Select an explicit dataset version and retain the verification metadata with
your analysis:

```python
result = fetch_data("uci:iris@1", return_info=True)
print(result.info.dataset_id)
print(result.info.registry_release, result.info.registry_index_sha256)
```

Pin a project's registry by checking its selector into
`.datamonger/selector.json`. The selector records the registry release, index
digest, and retrieval URL. See the package guides for registry selection and
offline workflows.

<!-- bundled-registry:start -->
All four clients bundle the stable `1.12.0` snapshot. Its selector is
[`registry/releases/1.12.0/selector.json`](registry/releases/1.12.0/selector.json).
<!-- bundled-registry:end -->

Only the registry index is bundled; dataset files are downloaded separately.

For shared storage or disconnected jobs, stage the pinned registry and raw
dataset files in a [portable artifact
store](packages/cli/README.md#portable-artifact-stores). All four clients can
read the same store, including from a read-only container image.

## Documentation

See the [documentation website](https://datamonger.dev/) for guides and API
reference.

## Citation

If you use Datamonger in your research, please cite the release you used. Select
that release in the [Zenodo archive](https://doi.org/10.5281/zenodo.23692468)
and export its citation. To cite Datamonger generally, use the concept DOI
`10.5281/zenodo.23692468`.

Machine-readable metadata is available in [CITATION.cff](CITATION.cff).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup and how to add or
revise datasets. Enter the repository's devenv shell and run the checks with:

```sh
devenv test
```

## License

Datamonger is licensed under the [MIT license](LICENSE). Datasets retain their
own licenses and terms, recorded in their registry metadata.
