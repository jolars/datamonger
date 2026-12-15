# Getting started

Choose Python, R, or Julia to load the UCI Seeds dataset into a data frame, or
use the command-line tool to export it. Releases that bundle Seeds can load it
offline on the first fetch. It contains measurements of 210 wheat kernels from
three varieties.

## Python

Install from PyPI with Python 3.11 or newer.

```sh
python -m pip install datamonger
```

```python
from datamonger import fetch_data

seeds = fetch_data("datamonger:charytanowicz2010")
```

See the [Python API reference](../package-pages/python/index.md).

## R

Install from CRAN.

```r
install.packages("datamonger")
```

Installing from source requires Cargo, Rust 1.82 or newer, and xz. See the [R
package guide](https://github.com/jolars/datamonger/blob/main/packages/r/README.md)
for platform requirements.

```r
library(datamonger)

seeds <- fetch_data("datamonger:charytanowicz2010")
```

See the [R vignette](../../packages/r/vignettes/introduction.Rmd) for dataset
discovery, citations, and offline use.

## Julia

Install from the General registry into your active environment with Julia 1.10
or newer.

```julia
using Pkg
Pkg.add("Datamonger")
```

```julia
using Datamonger

seeds = fetch_data("datamonger:charytanowicz2010")
```

See the [Julia API reference](../package-pages/julia/index.md) or follow the
[offline data workflow](../../packages/julia/tutorials/offline-workflow.md).

## Command line

On Linux and macOS, install the prebuilt CLI with the shell installer.

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://datamonger.dev/install | sh
```

On Windows x64 or ARM64, run the PowerShell installer, then open a new terminal
to use `datamonger`.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://datamonger.dev/install.ps1 | iex"
```

You can also download a binary from [GitHub
Releases](https://github.com/jolars/datamonger/releases) or install from
crates.io with Rust 1.89 or newer.

```sh
cargo install datamonger --locked
```

The platform archives include man pages and shell completions. See the [CLI
guide](https://github.com/jolars/datamonger/tree/main/packages/cli#man-pages-and-shell-completions)
for setup.

List datasets, inspect the Seeds record, and export the verified dataset.

```sh
datamonger list --source datamonger --offline
datamonger info datamonger:charytanowicz2010@1 --offline
datamonger fetch datamonger:charytanowicz2010@1 --output-dir ./data --offline
```

This writes `./data/data.parquet` and `./data/dataset.json`. Choose a new
directory for each export. Use
`datamonger fetch-artifacts datamonger:charytanowicz2010@1 --offline` to retrieve
the gzip CSV in its registered format. See the
[command-line reference](cli-reference.md) for all commands and options.

## Dataset versions and reproducibility

The [dataset catalog](../generated/datasets/index.md) lists valid references and
gives retrieval examples. A reference such as `datamonger:charytanowicz2010`
selects the default version in the active registry. Add `@1` to request version
1 explicitly.

To reproduce data access, record the dataset version and pin the registry with a
selector in `.datamonger/selector.json` at the root of your project. The
selector records the registry release, index digest, and retrieval URL. See the
[registries and reproducibility
guide](../../packages/julia/tutorials/reproducibility.md) for details.
