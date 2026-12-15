test_that("R stages exact registry bytes and decodes from a relocated store", {
  directory <- tempfile()
  dir.create(directory)
  on.exit(unlink(directory, recursive = TRUE), add = TRUE)
  cache <- file.path(directory, "cache")
  seeded <- seed_conformance_cache(cache)
  registry <- seeded$selector
  into <- file.path(directory, "store")
  name <- "conformance:mixed_csv@1"
  staged <- stage_data(c(name, name), into, registry = registry, cache_dir = cache, offline = TRUE)
  expect_identical(staged$dataset_ids, name)
  expect_equal(staged$artifacts_added, 1)
  expect_equal(staged$artifacts_reused, 0)
  index <- file.path(into, "store-v1", "indexes", "sha256", registry$index_sha256)
  expect_identical(dm_internal("sha256_file")(index), registry$index_sha256)

  relocated <- file.path(directory, "relocated")
  staged <- stage_data(
    name, relocated,
    store_dir = into, registry = registry,
    cache_dir = file.path(directory, "unused"), offline = TRUE
  )
  expect_equal(staged$artifacts_added, 1)
  expect_false(dir.exists(file.path(directory, "unused")))
  repeat_stage <- stage_data(
    name, relocated, store_dir = file.path(directory, "unmounted"),
    registry = registry, offline = TRUE
  )
  expect_equal(repeat_stage$artifacts_reused, 1)
  unlink(cache, recursive = TRUE)

  previous <- Sys.getenv("DATAMONGER_STORE", unset = NA_character_)
  on.exit(
    {
      if (is.na(previous)) Sys.unsetenv("DATAMONGER_STORE") else Sys.setenv(DATAMONGER_STORE = previous)
    },
    add = TRUE
  )
  Sys.setenv(DATAMONGER_STORE = relocated)
  expect_identical(data_info(name, registry = registry, cache_dir = cache)$dataset_id, name)
  expect_true(name %in% vapply(
    list_data(registry = registry, cache_dir = cache), `[[`, character(1), "dataset_id"
  ))
  expect_type(cite_data(name, registry = registry, cache_dir = cache), "character")
  result <- fetch_data(name, registry = registry, cache_dir = cache, offline = TRUE, return_info = TRUE)
  expect_identical(dim(result$data), c(5L, 4L))
  expect_identical(result$info$verification, "decoded")
  path <- fetch_artifact(name, registry = registry, cache_dir = cache, offline = TRUE)
  expect_true(startsWith(path, staged$destination))
  with_mocked_bindings(
    {
      if (.Platform$OS.type == "unix") {
        Sys.chmod(relocated, "0100")
      }
      tryCatch(
        expect_identical(fetch_artifact(name, registry = registry, offline = TRUE), path),
        finally = if (.Platform$OS.type == "unix") Sys.chmod(relocated, "0700")
      )
    },
    selected_cache_dir = function(...) stop("store hit resolved the default cache"),
    .package = "datamonger"
  )
  expect_false(dir.exists(cache))
  expect_identical(list.files(relocated, all.files = TRUE, no.. = TRUE), "store-v1")

  Sys.setenv(DATAMONGER_STORE = file.path(directory, "unavailable"))
  expect_identical(
    fetch_artifact(name, registry = registry, store_dir = relocated, offline = TRUE),
    path
  )
  expect_error(fetch_artifact(name, registry = registry, offline = TRUE), "cannot access artifact store")
})

test_that("bundled artifacts are checked between the store and cache", {
  directory <- tempfile()
  dir.create(directory)
  on.exit(unlink(directory, recursive = TRUE), add = TRUE)
  name <- "conformance:mixed_csv@1"
  seed_cache <- file.path(directory, "seed-cache")
  registry <- seed_conformance_cache(seed_cache)$selector
  store <- file.path(directory, "store")
  stage_data(name, store, registry = registry, cache_dir = seed_cache, offline = TRUE)
  digest <- data_info(name, registry = registry, store_dir = store, offline = TRUE)$artifacts[[1]]$sha256
  stored <- file.path(store, "store-v1", "artifacts", "sha256", digest)
  bundled <- file.path(directory, "bundled")
  bundled_path <- file.path(bundled, digest)
  dir.create(dirname(bundled_path), recursive = TRUE)
  file.copy(stored, bundled_path)
  cache <- file.path(directory, "cache")

  with_mocked_bindings(
    {
      fetch <- function() {
        fetch_artifact(name, registry = registry, cache_dir = cache, store_dir = store, offline = TRUE)
      }
      expect_identical(fetch(), normalizePath(stored, winslash = "/", mustWork = TRUE))
      unlink(stored)
      expect_identical(fetch(), bundled_path)
      result <- fetch_data(
        name, registry = registry, cache_dir = cache,
        store_dir = store, offline = TRUE, return_info = TRUE
      )
      expect_identical(dim(result$data), c(5L, 4L))
      expect_identical(result$info$verification, "decoded")
      expect_false(dir.exists(cache))

      cached <- file.path(cache, "objects", "sha256", digest)
      dir.create(dirname(cached), recursive = TRUE)
      file.copy(bundled_path, cached)
      writeBin(charToRaw("corrupt"), bundled_path)
      expect_identical(fetch(), cached)
    },
    bundled_store = function() bundled,
    .package = "datamonger"
  )
})

test_that("staging selects representation inputs or explicitly named raw files", {
  directory <- tempfile()
  dir.create(directory)
  on.exit(unlink(directory, recursive = TRUE), add = TRUE)
  cache <- file.path(directory, "cache")
  seeded <- seed_conformance_cache(cache)
  index <- seeded$index
  extra <- index$datasets[[2]]$artifacts[[1]]
  extra$name <- "notes"
  index$datasets[[1]]$artifacts[[2]] <- extra
  registry <- reseal_index(index, cache)
  into <- file.path(directory, "store")
  name <- "conformance:mixed_csv@1"
  stage_data(name, into, registry = registry, cache_dir = cache, offline = TRUE)
  expect_false(file.exists(file.path(into, "store-v1", "artifacts", "sha256", extra$sha256)))
  raw <- stage_data(
    name, into,
    registry = registry, cache_dir = cache, offline = TRUE, artifacts = "notes"
  )
  expect_equal(raw$artifacts_added, 1)
  expect_error(stage_data("conformance:mixed_csv", into, registry = registry), "explicit dataset versions")

  artifact <- fetch_artifact(name, artifact = "notes", registry = registry, store_dir = into)
  writeBin(charToRaw("corrupt"), artifact)
  expect_identical(
    fetch_artifact(name,
      artifact = "notes", registry = registry, cache_dir = cache,
      store_dir = into, offline = TRUE
    ),
    file.path(cache, "objects", "sha256", extra$sha256)
  )
  expect_error(
    stage_data(name, into, registry = registry, cache_dir = cache, offline = TRUE, artifacts = "notes"),
    "SHA-256 verification"
  )
  unlink(file.path(cache, "objects", "sha256", extra$sha256))
  expect_error(
    fetch_artifact(name,
      artifact = "notes", registry = registry, cache_dir = cache,
      store_dir = into, offline = TRUE
    ),
    "store object .* SHA-256 verification"
  )
})

test_that("staging writes the exact bundled index even on an offline artifact miss", {
  into <- tempfile()
  cache <- tempfile()
  on.exit(unlink(c(into, cache), recursive = TRUE), add = TRUE)
  registry <- dm_internal(".bundled_registry")
  expect_error(
    stage_data("uci:iris@1", into, registry = registry, cache_dir = cache, offline = TRUE),
    class = "datamonger_artifact_offline"
  )
  index <- file.path(into, "store-v1", "indexes", "sha256", registry$index_sha256)
  expect_identical(dm_internal("sha256_file")(index), registry$index_sha256)
})


test_that("staging refuses symlinked destination namespaces", {
  skip_on_os("windows")
  destination <- tempfile()
  outside <- tempfile()
  dir.create(outside)
  dir.create(file.path(destination, "store-v1"), recursive = TRUE)
  on.exit(unlink(c(destination, outside), recursive = TRUE), add = TRUE)
  stopifnot(file.symlink(outside, file.path(destination, "store-v1", "indexes")))
  expect_error(
    stage_data("uci:iris@1", destination, offline = TRUE),
    "expected a real directory in staging destination"
  )
  expect_length(list.files(outside, all.files = TRUE, no.. = TRUE), 0)
})
