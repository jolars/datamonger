# Datamonger

Datamonger is an R interface for public research datasets. You can look up a
dataset, fetch a particular version, and get the references to cite. Datamonger
checks the files it downloads and keeps a local copy for later use.

## Installation

Datamonger is under development and is not yet on CRAN. Install the development
version from GitHub with pak:

```r
# install.packages("pak")
pak::pak("jolars/datamonger/packages/r")
```

Installation requires Rust, Cargo, and xz. On Windows, install the Rtools build
for your R installation. Run `rustup target add x86_64-pc-windows-gnu` for x64 R
or `rustup target add aarch64-pc-windows-gnullvm` for ARM64 R.

## Getting started

Here is an example of reading the Iris dataset from the UCI Machine Learning
Repository into R.

```r
library(datamonger)

flowers <- fetch_data("uci:iris")
head(flowers)
```

In `"uci:iris"`, `uci` is the source and `iris` is the dataset name. Another
way to write the same call is `fetch_data("iris", source = "uci")`.
For datasets curated by Datamonger, the source is optional. For example,
`fetch_data("kohavi1996")` uses the `datamonger` source.

Iris is a data frame. For a sparse dataset such as `libsvm:heart_scale`,
`fetch_data()` returns a sparse feature matrix and a response vector.

```r
heart <- fetch_data("libsvm:heart_scale")
dim(heart$features)
head(heart$response)
```

If the source provides separate train and test splits, you can get them
with `data[["train"]]` and `data[["test"]]`.

## Find datasets

Use `list_data()` to see which datasets are available. For example, we can
use `data_info()` to check the license and source for Iris.

```r
list_data()

info <- data_info("uci:iris")
info
info$license
info$provenance
```

These calls only read the registry, which is Datamonger's catalog of dataset
versions. The package comes with a registry, so you can browse it offline.
When the registry describes preprocessing, the description refers to the
work already done to prepare the files.

Use `cite_data()` to get the references recorded for Iris.

```r
cat(cite_data("uci:iris"))
```

`cite_data()` includes upstream citation instructions and selects recommended
references when they are recorded. Use `include_all = TRUE` to see every
reference.

## Reproducible analyses

Here we select version 1 of Iris and save the retrieval metadata with the
registry selector. This gives us both the dataset version and the exact
registry we used to find it.

```r
registry <- active_registry()
result <- fetch_data("uci:iris@1", registry = registry, return_info = TRUE)
flowers <- result$data
result$info

saveRDS(list(registry = registry, info = result$info), "iris-provenance.rds")
```

The retrieval metadata also contains the checksums used to verify the data.
To use the same registry in another session, read back the saved selector.

```r
provenance <- readRDS("iris-provenance.rds")
flowers <- fetch_data("uci:iris@1", registry = provenance$registry)
```

## Caching and offline use

Once you have downloaded Iris, you can read the cached copy offline.

```r
flowers <- fetch_data("uci:iris@1", offline = TRUE)
```

An offline fetch raises an error if it cannot find a required file locally.
Use `cache_info()` to see what is in the cache and `cache_clean()` to remove
files. For a project with its own cache, pass the same `cache_dir` to each call.

```r
flowers <- fetch_data("uci:iris@1", cache_dir = "data-cache")
cache_info(cache_dir = "data-cache")
```

## Portable artifact stores

If you need to run an experiment on another machine, put the registry
selector in `.datamonger/selector.json` and gather the inputs with
`stage_data()`. Here we stage two dataset versions on a connected machine.

```r
stage_data(
  c("uci:iris@1", "libsvm:dna_scale@1"),
  into = "/project/benchmark-data"
)
```

`stage_data()` saves the registry index and the source files used by
`fetch_data()`. It reuses verified files from the store or R cache when
available. You can also stage particular source files by giving one dataset
version and supplying their names in `artifacts`.

On the other machine, point `fetch_data()` at the directory you staged.

```r
iris <- fetch_data(
  "uci:iris@1",
  store_dir = "/project/benchmark-data",
  offline = TRUE
)
```

Set `DATAMONGER_STORE` to use the same directory across calls. An explicit
`store_dir` takes precedence. The store can be read-only. Missing objects can
come from the private cache or, when networking is enabled, the usual download
locations.

For an [Apptainer image](../cli/README.md#apptainer), stage just the
experiment's inputs into a fresh directory, then include it and the project
selector in the image.

```r
stage_data(
  "uci:iris@1",
  into = "image-data",
  store_dir = "/project/benchmark-data",
  offline = TRUE
)
```

## Learn more

See the [getting started vignette](vignettes/introduction.Rmd) for more
examples, or use `?fetch_data`, `?data_info`, and `?cite_data` in R. The
[project website](https://datamonger.dev) introduces the other Datamonger
clients, and
[CONTRIBUTING.md](https://github.com/jolars/datamonger/blob/main/CONTRIBUTING.md)
covers local development.

## License

Datamonger is licensed under the [MIT license](LICENSE). You can find the
license and terms for a dataset in its metadata.
