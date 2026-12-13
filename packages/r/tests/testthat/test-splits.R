test_that("headerless delimited fetch uses the declared column layout", {
  case <- read_fixture_json("conformance", "headerless-delimited.json")
  cache_dir <- tempfile("datamonger-headerless-")
  registry <- seed_decoder_case(case, cache_dir, "gzip")
  result <- fetch_data(
    "conformance:headerless-delimited@1",
    registry = registry,
    cache_dir = cache_dir,
    offline = TRUE,
    return_info = TRUE
  )
  table <- result$data
  expect_identical(names(table), c("measurement", "count", "label", "enabled"))
  expect_identical(table$measurement[1], 1.5)
  expect_s3_class(table$count, "datamonger_int64")
  expect_identical(as.numeric(table$count[1]), 1)
  expect_identical(table$label[1], "alpha")
  expect_true(table$enabled[1])
  expect_identical(
    result$info$canonical_digest,
    case$manifest$representation$expect$verification[[1]]$digest
  )
})

test_that("literal tabs preserve the EURLEX57K record fields", {
  case <- read_fixture_json("conformance", "literal-tabs.json")
  cache_dir <- tempfile("datamonger-literal-tabs-")
  registry <- seed_decoder_case(case, cache_dir, "bzip2")
  fetch <- function() {
    fetch_data(
      "conformance:literal-tabs@1",
      registry = registry,
      cache_dir = cache_dir,
      offline = TRUE,
      return_info = TRUE
    )
  }
  if (!dm_internal("dm_supports_delimited_v4")() &&
      !identical(Sys.getenv("DM_REQUIRE_DELIMITED_V4"), "true")) {
    expect_error(fetch(), class = "datamonger_unsupported_decoder")
  } else {
    result <- fetch()
    expect_identical(result$data$document_id, c("32001R0001", "32019L0002"))
    expect_identical(result$data$labels, c("12 34", ""))
    expect_identical(
      result$data$text,
      c('"Rules" apply to caf\u00e9 owners.', 'Keep "" and an unmatched ".')
    )
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1]]$digest
    )
  }
})

test_that(
  "named splits preserve provider names, membership, and absent labels",
  {
    document <- read_fixture_json("conformance", "named-splits.json")
    for (case in document$cases) {
      for (compression in c("none", "gzip", "bzip2")) {
        cache_dir <- tempfile("datamonger-splits-")
        registry <- seed_decoder_case(case, cache_dir, compression)
        result <- fetch_data(
          paste0("conformance:", case$id, "@1"),
          registry = registry,
          cache_dir = cache_dir,
          offline = TRUE,
          return_info = TRUE
        )
        expect_s3_class(result$data, "datamonger_dataset_splits")
        expect_identical(
          names(result$data),
          vapply(case$expected_splits, `[[`, character(1), "name")
        )
        expected_bytes <- as.raw(strtoi(
          substring(
            case$expected_hex,
            seq(1L, nchar(case$expected_hex), 2L),
            seq(2L, nchar(case$expected_hex), 2L)
          ),
          16L
        ))
        expect_identical(
          result$info$canonical_digest,
          digest::digest(expected_bytes, algo = "sha256", serialize = FALSE)
        )
        expect_identical(result$info$verification, "decoded")
        expect_setequal(
          names(result$info$artifact_digests),
          names(case$artifact_paths)
        )
        unchecked <- fetch_data(
          paste0("conformance:", case$id, "@1"),
          registry = registry,
          cache_dir = cache_dir,
          offline = TRUE,
          verify_decoded = FALSE,
          return_info = TRUE
        )
        expect_identical(unchecked$data, result$data)
        expect_identical(unchecked$info$verification, "artifact")
        expect_null(unchecked$info$canonical_digest)
        for (expected in case$expected_splits) {
          split <- result$data[[expected$name]]
          if (identical(expected$kind, "sparse")) {
            expect_s3_class(split, "datamonger_sparse_dataset")
            expect_equal(
              unname(as.matrix(split$features)),
              do.call(rbind, lapply(expected$features, unlist))
            )
            expect_equal(as.numeric(split$response), unlist(expected$response))
          } else {
            expect_s3_class(split, "data.frame")
            expect_identical(names(split), unlist(expected$columns))
            for (column in names(split)) {
              expect_equal(
                as.numeric(split[[column]]),
                as.numeric(unlist(expected$values[[column]]))
              )
            }
          }
        }
        setup <- dm_internal("prepare_representation")(case$manifest)
        paths <- vapply(
          case$manifest$artifacts,
          function(artifact) {
            fixture_path("conformance", case$artifact_paths[[artifact$name]])
          },
          character(1)
        )
        decoded <- setup$decode(setup, paths, FALSE)
        expect_identical(
          dm_internal("canonical_bytes")(decoded$components),
          expected_bytes
        )
      }
    }
  }
)

test_that("invalid named split recipes use the shared failure category", {
  document <- read_fixture_json("conformance", "named-splits.json")
  for (invalid in document$invalid) {
    case <- document$cases[[1]]
    case$manifest$representation <- invalid$representation
    cache_dir <- tempfile("datamonger-invalid-split-")
    registry <- seed_decoder_case(case, cache_dir)
    expect_error(
      fetch_data(
        "conformance:three-provider-splits@1",
        registry = registry,
        cache_dir = cache_dir,
        offline = TRUE
      ),
      class = "datamonger_unsupported_decoder",
      info = invalid$id
    )
  }
})

test_that("named split verification detects reassigned membership and order", {
  for (mutation in c("order", "membership")) {
    case <- read_fixture_json("conformance", "named-splits.json")$cases[[1]]
    if (identical(mutation, "order")) {
      case$manifest$representation$options$splits <- rev(
        case$manifest$representation$options$splits
      )
    } else {
      case$manifest$representation$inputs$validation <- case$manifest$representation$inputs$train
    }
    cache_dir <- tempfile("datamonger-changed-split-")
    registry <- seed_decoder_case(case, cache_dir)
    expect_error(
      fetch_data(
        "conformance:three-provider-splits@1",
        registry = registry,
        cache_dir = cache_dir,
        offline = TRUE
      ),
      class = "datamonger_decoded_integrity"
    )
  }
})

test_that("multilabel public fetch verifies both splits", {
  skip_if(
    !dm_internal("dm_supports_libsvm_multilabel")(),
    "Requires the updated core."
  )
  case <- read_fixture_json("conformance", "libsvm-multilabel.json")
  cache_dir <- tempfile("datamonger-multilabel-")
  registry <- seed_decoder_case(case, cache_dir, "bzip2")
  result <- fetch_data(
    "conformance:multilabel@1",
    registry = registry,
    cache_dir = cache_dir,
    offline = TRUE,
    return_info = TRUE
  )
  expect_identical(names(result$data), c("train", "test"))
  expect_equal(
    as.matrix(result$data$test$response),
    matrix(c(0, 0, 1, 0), nrow = 1L)
  )
  expect_identical(
    result$info$canonical_digest,
    case$manifest$representation$expect$verification[[1]]$digest
  )
})

test_that("ranking public fetch verifies row-aligned query IDs", {
  skip_if(
    !dm_internal("dm_supports_svmlight_ranking")(),
    "Requires the updated core."
  )
  case <- read_fixture_json("conformance", "svmlight-ranking.json")
  cache_dir <- tempfile("datamonger-ranking-")
  registry <- seed_decoder_case(case, cache_dir, "gzip")
  result <- fetch_data(
    "conformance:ranking@1",
    registry = registry,
    cache_dir = cache_dir,
    offline = TRUE,
    return_info = TRUE
  )
  expect_identical(names(result$data), c("train", "test"))
  train <- result$data$train
  expect_s3_class(train, "datamonger_ranking_sparse_dataset")
  expect_identical(format(train$query_id), c("7", "9223372036854775807", "7"))
  expect_equal(as.numeric(train$response), c(1, 0, 2))
  expect_equal(as.matrix(train$features), matrix(c(2, 0, 0, 0, 0, -3), 3L))
  expect_identical(
    result$info$canonical_digest,
    case$manifest$representation$expect$verification[[1]]$digest
  )
})

test_that("sparse label joins preserve shard order and document IDs", {
  if (!dm_internal("dm_supports_sparse_label_join")()) {
    skip("requires a core with sparse label join support")
  }
  case <- read_fixture_json("conformance", "sparse-label-join.json")
  cache_dir <- tempfile("datamonger-sparse-label-join-")
  registry <- seed_decoder_case(case, cache_dir, "gzip")
  result <- fetch_data(
    "conformance:sparse-label-join@1", registry = registry,
    cache_dir = cache_dir, offline = TRUE, return_info = TRUE
  )
  expect_identical(names(result$data), c("train", "test"))
  expect_equal(as.numeric(result$data$train$document_id), c(20, 10))
  expect_equal(as.numeric(result$data$test$document_id), 30)
  expect_identical(result$data$train$label_codes, c("A", "Z"))
  expect_equal(as.matrix(result$data$train$features), rbind(
    c(0, 0.125, 0, 0), c(0.5, 0, 0, 0)
  ))
  expect_equal(as.matrix(result$data$train$response), rbind(c(0, 1), c(1, 1)))
  expect_identical(result$info$verification, "decoded")
})

test_that("XZ fetch verifies decoded data", {
  case <- read_fixture_json("conformance", "xz-artifact.json")
  cache_dir <- tempfile("datamonger-xz-")
  registry <- seed_decoder_case(case, cache_dir)
  fetch <- function() {
    fetch_data(
      "conformance:xz-libsvm@1",
      registry = registry, cache_dir = cache_dir, offline = TRUE, return_info = TRUE
    )
  }
  if (!identical(Sys.getenv("DM_REQUIRE_XZ"), "true") && !dm_supports_xz_artifacts()) {
    expect_error(fetch(), class = "datamonger_unsupported_decoder")
  } else {
    result <- fetch()
    expect_equal(unname(as.matrix(result$data$features)), rbind(c(1.5, 0, 0, -2), c(0, 3, 0, 0)))
    expect_equal(as.numeric(result$data$response), c(1, -1))
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1]]$digest
    )
  }
})

test_that("ZIP members public fetch shares one verified archive", {
  skip_if_not(dm_supports_zip_members())
  case <- read_fixture_json("conformance", "zip-members.json")
  cache_dir <- tempfile("datamonger-zip-")
  registry <- seed_decoder_case(case, cache_dir)
  result <- fetch_data(
    "conformance:three-provider-splits@1",
    registry = registry, cache_dir = cache_dir, offline = TRUE, return_info = TRUE
  )
  expect_identical(
    result$info$canonical_digest,
    case$manifest$representation$expect$verification[[1]]$digest
  )
})

test_that("named row ranges select from one verified ZIP member", {
  skip_if_not(dm_supports_zip_members())
  case <- read_fixture_json("conformance", "row-range-splits.json")
  cache_dir <- tempfile("datamonger-row-ranges-")
  registry <- seed_decoder_case(case, cache_dir)
  result <- fetch_data(
    "conformance:row-range-splits@1",
    registry = registry,
    cache_dir = cache_dir,
    offline = TRUE,
    return_info = TRUE
  )
  expect_identical(names(result$data), c("Test / ~", "train", "empty"))
  expect_identical(as.numeric(result$data[["Test / ~"]]$count), c(3, 4, 5))
  expect_true(is.na(result$data$train$count[2]))
  expect_identical(dim(result$data$empty), c(0L, 4L))
  expect_identical(names(result$info$artifact_digests), "data")
  expect_identical(
    result$info$canonical_digest,
    case$manifest$representation$expect$verification[[1]]$digest
  )

  case$manifest$representation$options$splits[[1]]$stop <- 6L
  registry <- seed_decoder_case(case, cache_dir)
  expect_error(
    fetch_data(
      "conformance:row-range-splits@1",
      registry = registry,
      cache_dir = cache_dir,
      offline = TRUE,
      verify_decoded = FALSE
    ),
    class = "datamonger_decode"
  )
})

test_that("named row ranges from one LIBSVM file preserve sparse data", {
  case <- read_fixture_json("conformance", "sparse-row-range-splits.json")
  cache_dir <- tempfile("datamonger-sparse-row-ranges-")
  registry <- seed_decoder_case(case, cache_dir)
  result <- fetch_data(
    "conformance:sparse-row-range-splits@1",
    registry = registry,
    cache_dir = cache_dir,
    offline = TRUE,
    return_info = TRUE
  )
  expect_identical(names(result$data), c("test/~", "train", "empty"))
  expect_equal(
    as.matrix(result$data$train$features),
    rbind(c(1.5, 0, 0, -2), c(0, 3, 0, 0))
  )
  expect_identical(as.numeric(result$data[["test/~"]]$response), -1)
  expect_identical(dim(result$data$empty$features), c(0L, 4L))
  expect_identical(
    result$info$canonical_digest,
    case$manifest$representation$expect$verification[[1]]$digest
  )
})

test_that("RDS fetch verifies tables and named arrays", {
  cases <- c(
    read_fixture_json("conformance", "rds.json")$cases,
    read_fixture_json("conformance", "rdata.json")$cases
  )
  for (case in cases) {
    cache_dir <- tempfile("datamonger-rds-")
    registry <- seed_decoder_case(case, cache_dir, "gzip")
    reference <- paste0("conformance:", case$manifest$name, "@1")
    options <- case$manifest$representation$options
    workspace <- identical(case$manifest$representation$decoder, "rdata")
    validate <- if (workspace) dm_validate_rdata_v1 else dm_validate_rds_v1
    support <- validate(as.character(jsonlite::toJSON(
      options,
      auto_unbox = TRUE
    )))
    if (!is.null(support$category)) {
      if (workspace) {
        expect_false(identical(Sys.getenv("DM_REQUIRE_RDATA"), "true"))
      }
      expect_identical(support$category, "unsupported-decoder")
      expect_match(support$message, "updated native library")
      expect_error(
        fetch_data(reference, registry = registry, cache_dir = cache_dir, offline = TRUE),
        "updated native library",
        class = "datamonger_unsupported_decoder"
      )
      next
    }
    result <- fetch_data(
      reference,
      registry = registry,
      cache_dir = cache_dir,
      offline = TRUE,
      return_info = TRUE
    )
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1]]$digest
    )
    if (endsWith(case$manifest$name, "-table")) {
      expect_s3_class(result$data, "data.frame")
      expect_identical(result$data$count, 1:3)
      expect_identical(result$data$score, c(NA_real_, NaN, -2.5))
    } else {
      expect_identical(
        result$data$X,
        matrix(c(1L, 3L, NA_integer_, 2L, 4L, 6L), nrow = 2, byrow = TRUE)
      )
      expect_identical(result$data$columns, c("a", "b", "c"))
    }
  }
})

test_that("XLSX fetch verifies workbook contents", {
  case <- read_fixture_json("conformance", "xlsx.json")
  cache_dir <- tempfile("datamonger-xlsx-")
  registry <- seed_decoder_case(case, cache_dir)
  reference <- "conformance:xlsx-table@1"
  options <- as.character(jsonlite::toJSON(
    case$manifest$representation$options, auto_unbox = TRUE
  ))
  support <- dm_validate_xlsx_v1(options)
  if (identical(support$category, "unsupported-decoder") &&
    !identical(Sys.getenv("DM_REQUIRE_XLSX"), "true")) {
    expect_error(
      fetch_data(reference, registry = registry, cache_dir = cache_dir, offline = TRUE),
      class = "datamonger_unsupported_decoder"
    )
  } else {
    result <- fetch_data(
      reference, registry = registry, cache_dir = cache_dir,
      offline = TRUE, return_info = TRUE
    )
    expect_s3_class(result$data, "data.frame")
    expect_identical(result$data$label, c("  zero&one ", NA_character_, "123", ""))
    expect_identical(result$data$date[[1]], "1904-01-02T12:00:00")
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1]]$digest
    )
  }
})

test_that("Parquet fetch preserves typed columns and verifies their digest", {
  case <- read_fixture_json("conformance", "parquet.json")
  cache_dir <- tempfile("datamonger-parquet-")
  registry <- seed_decoder_case(case, cache_dir)
  reference <- "conformance:parquet-table@1"
  options <- as.character(jsonlite::toJSON(
    case$manifest$representation$options, auto_unbox = TRUE
  ))
  support <- dm_validate_parquet_v1(options)
  if (identical(support$category, "unsupported-decoder") &&
    !identical(Sys.getenv("DM_REQUIRE_PARQUET"), "true")) {
    expect_error(
      fetch_data(reference, registry = registry, cache_dir = cache_dir, offline = TRUE),
      class = "datamonger_unsupported_decoder"
    )
  } else {
    result <- fetch_data(
      reference, registry = registry, cache_dir = cache_dir,
      offline = TRUE, return_info = TRUE
    )
    expect_s3_class(result$data, "data.frame")
    expect_identical(result$data$label, c("\u00e9", NA_character_, "", "  text "))
    expect_identical(
      unclass(result$data$count), c("9007199254740993", NA_character_, "-9223372036854775808", "0")
    )
    expect_identical(result$data$enabled, c(TRUE, FALSE, TRUE, FALSE))
    expect_identical(result$data$reading, c(NA_real_, NaN, 3.125, -1))
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1]]$digest
    )
  }
})

test_that("task column selections preserve the full decoded matrix", {
  case <- read_fixture_json("conformance", "task-feature-columns.json")
  cache_dir <- tempfile("datamonger-task-columns-")
  registry <- seed_decoder_case(case, cache_dir)
  reference <- "conformance:small_libsvm@1"
  info <- data_info(reference, registry = registry, cache_dir = cache_dir, offline = TRUE)
  result <- fetch_data(
    reference, registry = registry, cache_dir = cache_dir,
    offline = TRUE, return_info = TRUE
  )

  expect_identical(info$tasks, case$manifest$tasks)
  expected <- case$manifest$representation$expect$verification[[1]]
  expect_identical(result$info$canonical_digest, expected$digest)
  expect_identical(dim(result$data$features), c(2L, 4L))
  columns <- unlist(info$tasks[[1]]$features$columns)
  expect_equal(
    as.matrix(result$data$features[, columns]),
    do.call(rbind, lapply(case$expected_predictors, unlist))
  )
})

test_that("sparse ARFF fetch verifies features and the numeric target", {
  case <- read_fixture_json("conformance", "sparse-arff.json")
  cache_dir <- tempfile("datamonger-sparse-arff-")
  registry <- seed_decoder_case(case, cache_dir)
  reference <- "conformance:sparse-arff-regression@1"
  options <- as.character(jsonlite::toJSON(
    case$manifest$representation$options, auto_unbox = TRUE
  ))
  support <- dm_validate_sparse_arff_v1(options)
  if (identical(support$category, "unsupported-decoder") &&
    !identical(Sys.getenv("DM_REQUIRE_SPARSE_ARFF"), "true")) {
    expect_error(
      fetch_data(reference, registry = registry, cache_dir = cache_dir, offline = TRUE),
      class = "datamonger_unsupported_decoder"
    )
  } else {
    result <- fetch_data(
      reference, registry = registry, cache_dir = cache_dir,
      offline = TRUE, return_info = TRUE
    )
    expect_s3_class(result$data, "datamonger_sparse_dataset")
    expect_s4_class(result$data$features, "dgRMatrix")
    expect_equal(
      as.matrix(result$data$features),
      rbind(c(2, 0, -0.5), c(0, 0, 0), c(0, 3, 0))
    )
    expect_identical(result$data$response, c(1.25, 0, -2))
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1]]$digest
    )
  }
})

test_that("TAR named members decode through public fetch", {
  for (case in read_fixture_json("conformance", "tar-members.json")$cases) {
    cache_dir <- tempfile("datamonger-tar-")
    registry <- seed_decoder_case(case, cache_dir)
    reference <- paste0("conformance:", case$id, "@1")
    if (!dm_supports_tar_members() &&
        !identical(Sys.getenv("DM_REQUIRE_TAR_MEMBERS"), "true")) {
      expect_error(
        fetch_data(reference, registry = registry, cache_dir = cache_dir, offline = TRUE),
        class = "datamonger_unsupported_decoder"
      )
      next
    }
    result <- fetch_data(
      reference,
      registry = registry, cache_dir = cache_dir, offline = TRUE, return_info = TRUE
    )
    expect_equal(
      unname(as.matrix(result$data$features)),
      rbind(c(1.5, 0, 0, -2), c(0, 3, 0, 0))
    )
    expect_equal(as.numeric(result$data$response), c(1, -1))
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1]]$digest
    )
  }
})

test_that("NumPy arrays preserve image coordinates and frame IDs", {
  cases <- read_fixture_json("conformance", "npy.json")$cases
  for (case in cases) {
    name <- case$manifest$name
    cache_dir <- tempfile("datamonger-npy-")
    registry <- seed_decoder_case(case, cache_dir, "gzip")
    reference <- paste0("conformance:", name, "@1")
    if (!is.null(dm_npy_input_roles('{"components":["data"]}')$category)) {
      expect_false(identical(Sys.getenv("DM_REQUIRE_NPY"), "true"))
      expect_error(
        fetch_data(reference, registry = registry, cache_dir = cache_dir, offline = TRUE),
        class = "datamonger_unsupported_decoder"
      )
      next
    }
    result <- fetch_data(
      reference, registry = registry, cache_dir = cache_dir, offline = TRUE,
      return_info = TRUE
    )
    expect_identical(result$info$canonical_form, 2L)
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1]]$digest
    )
    data <- result$data
    if (identical(name, "sidd-arrays")) {
      expect_identical(dim(data$noisy), c(2L, 4L, 5L, 3L))
      expect_identical(data$noisy[2, 3, 4, 1], as.raw(99))
      expect_identical(data$reference[2, 3, 4, 1], as.raw(219))
      expect_identical(as.character(data$pair_ids), c("101", "9223372036854775807"))
    } else {
      expect_identical(dim(data$frames), c(4L, 2L, 5L, 3L))
      expect_identical(as.character(data$frame_ids), c("107", "109", "112", "119"))
      index <- match(data$evaluation_frame_id, data$frame_ids)
      expect_identical(index, 3L)
      expect_identical(data$frames[index, 2, 4, 1], as.raw(84))
      expect_identical(data$evaluation_mask, matrix(
        c(FALSE, FALSE, TRUE, TRUE, FALSE, TRUE, FALSE, FALSE, FALSE, FALSE),
        nrow = 2, byrow = TRUE
      ))
    }
    artifact_only <- fetch_data(
      reference, registry = registry, cache_dir = cache_dir, offline = TRUE,
      return_info = TRUE, verify_decoded = FALSE
    )
    expect_null(artifact_only$info$canonical_digest)
  }
})

test_that("HDF5 arrays preserve axes, types, and values", {
  case <- read_fixture_json("conformance", "hdf5.json")$cases[[1L]]
  cache_dir <- tempfile("datamonger-hdf5-")
  registry <- seed_decoder_case(case, cache_dir)
  options <- jsonlite::toJSON(case$manifest$representation$options, auto_unbox = TRUE)
  fetch <- function(verify_decoded = TRUE) {
    fetch_data(
      "conformance:hdf5-arrays@1", registry = registry, cache_dir = cache_dir,
      offline = TRUE, return_info = TRUE, verify_decoded = verify_decoded
    )
  }
  if (!is.null(dm_validate_hdf5_v1(as.character(options))$category) &&
      !identical(Sys.getenv("DM_REQUIRE_HDF5"), "true")) {
    expect_error(fetch(), class = "datamonger_unsupported_decoder")
  } else {
    result <- fetch()
    expect_identical(result$info$canonical_form, 2L)
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1L]]$digest
    )
    data <- result$data
    expect_identical(names(data), c("frames", "ids", "offsets", "mask", "pixels", "empty", "filled"))
    expect_identical(dim(data$frames), c(2L, 3L, 4L))
    expect_identical(data$frames[2L, 3L, 4L], 5.75)
    expect_true(is.nan(data$frames[1L, 2L, 2L]))
    expect_identical(as.character(data$ids), c("0", "9007199254740993", "9223372036854775807"))
    expect_identical(as.character(data$offsets[1L, 2L]), "-1")
    expect_identical(data$mask, c(FALSE, TRUE, TRUE))
    expect_identical(data$pixels[1L, 2L], as.raw(255))
    expect_identical(dim(data$empty), c(2L, 0L, 3L))
    expect_identical(data$filled, c(1.5, -0.0, -3.25, -3.25, -3.25))
    expect_null(fetch(verify_decoded = FALSE)$info$canonical_digest)
  }
})

test_that("GEO tables fetch from gzip and match their canonical digest", {
  for (case in read_fixture_json("conformance", "geo-table.json")$cases) {
    cache_dir <- tempfile("datamonger-geo-")
    registry <- seed_decoder_case(case, cache_dir, "gzip")
    reference <- paste0("conformance:", case$manifest$name, "@1")
    encoded <- as.character(jsonlite::toJSON(
      case$manifest$representation$options, auto_unbox = TRUE
    ))
    support <- dm_validate_geo_table_v1(encoded)
    if (identical(support$category, "unsupported-decoder") &&
        !identical(Sys.getenv("DM_REQUIRE_GEO_TABLE"), "true")) {
      expect_error(
        fetch_data(reference, registry = registry, cache_dir = cache_dir, offline = TRUE),
        class = "datamonger_unsupported_decoder"
      )
      next
    }
    result <- fetch_data(
      reference, registry = registry, cache_dir = cache_dir,
      offline = TRUE, return_info = TRUE
    )
    expect_s3_class(result$data, "data.frame")
    expect_identical(
      result$info$canonical_digest,
      case$manifest$representation$expect$verification[[1]]$digest
    )
  }
})

test_that("dense integer splits fetch row-aligned labels", {
  case <- read_fixture_json("conformance", "dense-text-splits.json")
  cache_dir <- tempfile("datamonger-dense-text-")
  registry <- seed_decoder_case(case, cache_dir, "gzip")
  fetch <- function() {
    fetch_data(
      "conformance:dense-text-splits@1",
      registry = registry,
      cache_dir = cache_dir,
      offline = TRUE,
      return_info = TRUE
    )
  }
  if (!dm_internal("dm_supports_dense_text_splits")() &&
      !identical(Sys.getenv("DM_REQUIRE_DENSE_TEXT_SPLITS"), "true")) {
    expect_error(fetch(), class = "datamonger_unsupported_decoder")
    return()
  }
  result <- fetch()
  expect_identical(names(result$data), c("train/~", "test"))
  train <- result$data[["train/~"]]
  expect_identical(dim(train$features), c(2L, 2L))
  expect_identical(as.numeric(train$features), c(0, -2, 7, 3))
  expect_identical(as.numeric(train$response), c(1, -1))
  expect_identical(dim(result$data$test$features), c(1L, 2L))
  expect_null(result$data$test$response)
  expect_identical(
    result$info$canonical_digest,
    case$manifest$representation$expect$verification[[1]]$digest
  )
})
