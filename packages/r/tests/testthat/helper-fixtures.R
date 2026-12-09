Sys.unsetenv("DATAMONGER_STORE")

fixture_path <- function(...) {
  testthat::test_path("fixtures", ...)
}

read_fixture_json <- function(...) {
  jsonlite::fromJSON(
    fixture_path(...),
    simplifyVector = FALSE,
    bigint_as_char = TRUE
  )
}

dm_internal <- function(name) {
  getFromNamespace(name, "datamonger")
}

write_bytes <- function(contents) {
  path <- tempfile()
  writeBin(contents, path)
  path
}

write_text <- function(text) {
  write_bytes(charToRaw(enc2utf8(text)))
}

conformance_recipe <- function(index) {
  read_fixture_json("conformance", "cases.json")$cases[[index]]$recipe
}

compress_fixture <- function(path, compression) {
  destination <- tempfile()
  connection <- switch(
    compression,
    gzip = gzfile(destination, "wb"),
    bzip2 = bzfile(destination, "wb")
  )
  writeBin(readBin(path, "raw", n = file.info(path)$size), connection)
  close(connection)
  destination
}

seed_conformance_cache <- function(cache_dir) {
  selector <- read_fixture_json("registry", "selector.json")
  index <- read_fixture_json("registry", "index.json")
  registry_dir <- file.path(cache_dir, "registries", "sha256")
  object_dir <- file.path(cache_dir, "objects", "sha256")
  dir.create(registry_dir, recursive = TRUE)
  dir.create(object_dir, recursive = TRUE)
  file.copy(
    fixture_path("registry", "index.json"),
    file.path(registry_dir, selector$index_sha256)
  )

  artifacts <- list.files(
    fixture_path("conformance", "artifacts"),
    full.names = TRUE
  )
  for (path in artifacts) {
    raw <- readBin(path, "raw", n = file.info(path)$size)
    digest <- digest::digest(raw, algo = "sha256", serialize = FALSE)
    file.copy(path, file.path(object_dir, digest))
  }
  list(selector = do.call(registry_selector, selector), index = index)
}

reseal_index <- function(index, cache_dir, transform = identity) {
  text <- jsonlite::toJSON(
    index,
    auto_unbox = TRUE,
    null = "null",
    digits = NA,
    pretty = FALSE
  )
  contents <- charToRaw(transform(text))
  digest <- digest::digest(contents, algo = "sha256", serialize = FALSE)
  directory <- file.path(cache_dir, "registries", "sha256")
  dir.create(directory, recursive = TRUE, showWarnings = FALSE)
  writeBin(contents, file.path(directory, digest))
  registry_selector(index$release, digest, "https://example.com/index.json")
}

seed_decoder_case <- function(case, cache_dir, compression = "none") {
  dataset <- case$manifest
  directory <- file.path(cache_dir, "objects", "sha256")
  dir.create(directory, recursive = TRUE, showWarnings = FALSE)
  for (i in seq_along(dataset$artifacts)) {
    artifact <- dataset$artifacts[[i]]
    path <- fixture_path("conformance", case$artifact_paths[[artifact$name]])
    if (!identical(compression, "none")) {
      path <- compress_fixture(path, compression)
      artifact$compression <- compression
    }
    contents <- readBin(path, "raw", n = file.info(path)$size)
    artifact$size <- length(contents)
    artifact$sha256 <- digest::digest(
      contents,
      algo = "sha256",
      serialize = FALSE
    )
    writeBin(contents, file.path(directory, artifact$sha256))
    dataset$artifacts[[i]] <- artifact
  }
  index <- list(
    schema_version = dataset$schema_version,
    release = "named-splits-test",
    datasets = list(dataset),
    defaults = list()
  )
  reseal_index(index, cache_dir)
}
