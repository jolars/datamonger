test_that("registry JSON preserves UTF-8 under an ASCII locale", {
  previous <- Sys.getlocale("LC_CTYPE")
  on.exit(Sys.setlocale("LC_CTYPE", previous), add = TRUE)
  Sys.setlocale("LC_CTYPE", "C")

  contents <- charToRaw('{"\u03b1":"Test / \u03b1~"}')
  parsed <- dm_internal("parse_json_raw")(contents, "test registry")
  expect_identical(parsed, setNames(list("Test / \u03b1~"), "\u03b1"))
})

test_that("registry selectors validate their strong identity", {
  selected <- registry_selector(
    release = "candidate-0002",
    index_sha256 = paste(rep("a", 64), collapse = ""),
    index_url = "https://example.com/index.json"
  )
  expect_s3_class(selected, "datamonger_registry")
  expect_identical(selected$schema_version, 1L)

  expect_error(
    registry_selector("candidate", "ABC", "https://example.com/index.json"),
    class = "datamonger_registry_integrity"
  )
  expect_error(
    registry_selector(
      "candidate",
      paste(rep("a", 64), collapse = ""),
      "file:///tmp/index"
    ),
    class = "datamonger_registry"
  )
  expect_error(
    registry_selector(
      "candidate",
      paste(rep("a", 64), collapse = ""),
      "https://example.com bad"
    ),
    class = "datamonger_registry"
  )
})

test_that("session and nearest-project selectors have defined precedence", {
  old <- active_registry(project_dir = tempdir())
  on.exit(set_registry(NULL), add = TRUE)
  selected <- registry_selector(
    "session-1",
    paste(rep("b", 64), collapse = ""),
    "https://example.com/index.json"
  )

  set_registry(selected)
  expect_identical(active_registry(project_dir = tempdir()), selected)
  set_registry(NULL)
  expect_identical(active_registry(project_dir = tempdir()), old)
})

test_that("the nearest project selector is used after the session setting", {
  root <- tempfile("datamonger-project-")
  child <- file.path(root, "analysis", "notebooks")
  dir.create(child, recursive = TRUE)
  selector_dir <- file.path(root, "analysis", ".datamonger")
  dir.create(selector_dir)
  digest <- paste(rep("c", 64), collapse = "")
  jsonlite::write_json(
    list(
      schema_version = 1L,
      release = "project-1",
      index_sha256 = digest,
      index_url = "https://example.com/index.json"
    ),
    file.path(selector_dir, "selector.json"),
    auto_unbox = TRUE
  )

  selected <- active_registry(project_dir = child)

  expect_identical(selected$release, "project-1")
  expect_identical(selected$index_sha256, digest)
})

test_that("the bundled registry is a verified offline trust root", {
  listed <- list_data(cache_dir = tempfile("datamonger-cache-"), offline = TRUE)

  expect_true(all(
    c(
      "libsvm:cadata@1",
      "libsvm:colon-cancer@1",
      "libsvm:dna_scale@1",
      "libsvm:glass_scale@1",
      "libsvm:heart_scale@1",
      "libsvm:triazines_scale@1",
      "uci:abalone@1",
      "uci:breast-cancer-wisconsin-diagnostic@1",
      "uci:iris@1",
      "uci:wholesale-customers@1",
      "uci:wine-quality@1"
    ) %in%
      vapply(listed, `[[`, character(1), "dataset_id")
  ))
})

test_that("registry loading and cache inspection agree on supported index schemas", {
  parse_index <- dm_internal("parse_registry_index")
  references <- dm_internal("registry_references")
  maximum <- dm_internal(".max_index_schema_version")
  release <- "schema-test"
  index_bytes <- function(schema_field) {
    charToRaw(paste0(
      '{"release":"', release, '","datasets":[],"defaults":[]', schema_field, "}"
    ))
  }

  for (version in c(1L, maximum)) {
    contents <- index_bytes(paste0(',"schema_version":', version))
    expect_identical(parse_index(contents, list(release = release))$schema_version, version)
    expect_identical(references(contents)$release, release)
  }

  for (value in c("0", maximum + 1L, "1.0", '"1"', "true", "[1]", "null")) {
    contents <- index_bytes(paste0(',"schema_version":', value))
    expect_error(
      parse_index(contents, list(release = release)),
      class = "datamonger_unsupported_registry",
      info = value
    )
    expect_null(references(contents)$release)
  }

  contents <- index_bytes(',"schema_version_other":1')
  expect_error(
    parse_index(contents, list(release = release)),
    class = "datamonger_unsupported_registry"
  )
  expect_null(references(contents)$release)
})

test_that("resolving a dataset requires a schema supported by its index", {
  cache_dir <- tempfile("datamonger-cache-")
  index <- read_fixture_json("registry", "index.json")
  index$schema_version <- 1L
  for (version in list(2L, "1", TRUE, NULL)) {
    index$datasets[[1]]$schema_version <- version
    expect_error(
      data_info(
        "conformance:mixed_csv@1",
        registry = reseal_index(index, cache_dir),
        cache_dir = cache_dir,
        offline = TRUE
      ),
      "unsupported dataset schema",
      class = "datamonger_unsupported_registry"
    )
  }
})

test_that("bundled registry verification checks the decompressed bytes", {
  registry <- dm_internal(".bundled_registry")
  altered <- charToRaw("{}")
  testthat::with_mocked_bindings(
    expect_error(
      list_data(registry = registry, cache_dir = tempfile(), offline = TRUE),
      class = "datamonger_registry_integrity"
    ),
    bundled_registry_bytes = function() altered,
    .package = "datamonger"
  )
})
