selected_registry <- function(registry) {
  registry %||% active_registry()
}

selected_cache_dir <- function(cache_dir) {
  datamonger_cache_dir(cache_dir)
}

dataset_artifacts <- function(dataset) {
  artifacts <- require_array(dataset$artifacts, "dataset artifacts")
  lapply(artifacts, require_object, field = "artifact")
}

select_artifact <- function(dataset, artifact = NULL) {
  artifacts <- dataset_artifacts(dataset)
  names <- vapply(
    artifacts,
    function(value) require_string(value$name, "artifact name"),
    character(1)
  )

  if (is.null(artifact)) {
    if (length(artifacts) == 1L) {
      return(artifacts[[1]])
    }

    dm_abort(
      "datamonger_artifact_selection",
      paste0(
        "artifact name is required; available artifacts: ",
        paste(names, collapse = ", ")
      )
    )
  }

  match <- which(names == artifact)

  if (length(match) != 1L) {
    dm_abort(
      "datamonger_artifact_selection",
      paste0(
        "unknown artifact '",
        artifact,
        "'; available artifacts: ",
        paste(names, collapse = ", ")
      )
    )
  }

  artifacts[[match]]
}

representation_artifacts <- function(dataset, representation, roles) {
  inputs <- require_object(representation$inputs, "representation inputs")

  if (!identical(sort(names(inputs)), sort(roles))) {
    abort_category(
      "unsupported-registry",
      paste0(
        "representation inputs must be exactly: ",
        paste(roles, collapse = ", ")
      )
    )
  }

  artifacts <- dataset_artifacts(dataset)
  artifact_names <- vapply(artifacts, `[[`, character(1), "name")

  lapply(roles, function(role) {
    name <- require_string(
      inputs[[role]],
      paste0("representation input ", role)
    )
    match <- which(artifact_names == name)

    if (length(match) != 1L) {
      abort_category(
        "unsupported-registry",
        paste0("representation input refers to unknown artifact '", name, "'")
      )
    }

    artifacts[[match]]
  })
}

artifact_locations <- function(artifact) {
  name <- require_string(artifact$name, "artifact name")
  distribution <- require_string(artifact$distribution, "artifact distribution")

  if (identical(distribution, "metadata-only")) {
    abort_category(
      "artifact-unavailable",
      paste0("artifact '", name, "' is metadata-only")
    )
  }

  if (!(distribution %in% c("mirror", "upstream-only"))) {
    abort_category(
      "unsupported-registry",
      paste0("artifact '", name, "' has unsupported distribution")
    )
  }

  downloads <- require_array(artifact$downloads, "artifact downloads")

  if (!length(downloads)) {
    abort_category(
      "unsupported-registry",
      "artifact has no retrieval locations"
    )
  }

  vapply(
    downloads,
    function(download) {
      require_object(download, "artifact download")
      kind <- require_string(download$kind, "artifact download kind")

      if (!(kind %in% c("mirror", "upstream"))) {
        abort_category(
          "unsupported-registry",
          "unsupported artifact download kind"
        )
      }

      url <- require_string(download$url, "artifact download URL")

      if (!is_http_url(url)) {
        abort_category(
          "unsupported-registry",
          "artifact download URL is invalid"
        )
      }

      url
    },
    character(1)
  )
}

artifact_request <- function(artifact) {
  urls <- artifact_locations(artifact)
  digest <- require_string(artifact$sha256, "artifact SHA-256")

  if (!grepl(.sha256_pattern, digest, perl = TRUE)) {
    abort_category("unsupported-registry", "artifact SHA-256 is invalid")
  }

  list(
    digest = digest,
    size = require_integer(artifact$size, "artifact size"),
    urls = urls
  )
}

retrieve_artifact <- function(artifact, cache_dir, offline, store_root = NULL) {
  retrieve_artifact_object(
    artifact_request(artifact),
    cache_dir,
    offline,
    store_root
  )
}

retrieve_artifact_object <- function(request, cache_dir, offline, store_root) {
  stored <- store_artifact(store_root, request$digest, request$size)

  if (!is.null(stored$value)) {
    return(list(path = stored$value, lease = NULL))
  }

  bundled_root <- bundled_store()

  if (!is.null(bundled_root)) {
    bundled <- probe_store_file(file.path(bundled_root, request$digest), function(path) {
      if (matches_cache_object(path, request$digest, request$size)) path else NULL
    })

    if (!is.null(bundled$value)) {
      return(list(path = bundled$value, lease = NULL))
    }
  }

  store_fallback(
    stored$reason,
    retrieve_cached_object(
      cache_dir = cache_dir,
      namespace = "objects",
      digest = request$digest,
      size = request$size,
      urls = request$urls,
      offline = offline,
      integrity_class = "datamonger_artifact_integrity",
      offline_class = "datamonger_artifact_offline",
      retrieval_class = "datamonger_retrieval_exhausted"
    )
  )
}

#' @rdname data
#' @export
fetch_artifact <- function(
  name,
  source = NULL,
  version = NULL,
  artifact = NULL,
  registry = NULL,
  cache_dir = NULL,
  offline = FALSE,
  store_dir = NULL
) {
  reference <- parse_dataset_reference(name, source, version)
  source <- reference$source
  name <- reference$name
  version <- reference$version
  registry <- selected_registry(registry)
  store_root <- selected_store(store_dir)
  index <- load_registry(registry, cache_dir, offline, store_root)
  dataset <- resolve_dataset(index, source, name, version)
  leased <- retrieve_artifact(
    select_artifact(dataset, artifact),
    cache_dir,
    offline,
    store_root
  )

  release_lock(leased$lease)

  leased$path
}

new_data_info <- function(dataset, registry) {
  representation <- require_object(
    dataset$representation,
    "dataset representation"
  )

  expect <- require_object(representation$expect, "representation expectation")
  citation_info <- citation_metadata(dataset)

  structure(
    list(
      dataset_id = paste0(
        dataset$source,
        ":",
        dataset$name,
        "@",
        dataset$version
      ),
      source = require_string(dataset$source, "dataset source"),
      name = require_string(dataset$name, "dataset name"),
      version = require_string(dataset$version, "dataset version"),
      registry_release = registry$release,
      registry_index_sha256 = registry$index_sha256,
      title = require_string(dataset$title, "dataset title"),
      description = require_string(dataset$description, "dataset description"),
      modality = require_string(dataset$modality, "dataset modality"),
      provenance = require_object(dataset$provenance, "dataset provenance"),
      license = require_object(dataset$license, "dataset license"),
      artifacts = dataset_artifacts(dataset),
      representation = representation,
      expected_components = require_array(
        expect$components,
        "expected components"
      ),
      verification_records = require_array(
        expect$verification,
        "verification records"
      ),
      related = dataset$related %||% list(),
      tasks = dataset$tasks %||% list(),
      citations = citation_info$citations,
      citation_instructions = citation_info$citation_instructions,
      preprocessing = preprocessing_metadata(dataset)
    ),
    class = "datamonger_data_info"
  )
}

#' @rdname data
#' @export
data_info <- function(
  name,
  source = NULL,
  version = NULL,
  registry = NULL,
  cache_dir = NULL,
  offline = FALSE,
  store_dir = NULL
) {
  reference <- parse_dataset_reference(name, source, version)
  source <- reference$source
  name <- reference$name
  version <- reference$version
  registry <- selected_registry(registry)
  store_root <- selected_store(store_dir)
  index <- load_registry(registry, cache_dir, offline, store_root)

  new_data_info(resolve_dataset(index, source, name, version), registry)
}

#' @rdname data
#' @export
list_data <- function(
  registry = NULL,
  cache_dir = NULL,
  offline = FALSE,
  store_dir = NULL
) {
  registry <- selected_registry(registry)
  store_root <- selected_store(store_dir)
  index <- load_registry(registry, cache_dir, offline, store_root)

  lapply(index$datasets, function(dataset) {
    source <- require_string(dataset$source, "dataset source")
    name <- require_string(dataset$name, "dataset name")
    version <- require_string(dataset$version, "dataset version")
    new_data_info(resolve_dataset(index, source, name, version), registry)
  })
}

component_matches <- function(component, expectation) {
  if (
    !identical(component$kind, expectation$kind) ||
      !identical(component$name, expectation$name) ||
      !identical(
        component$logical_type,
        expectation$type %||% component$logical_type
      )
  ) {
    return(FALSE)
  }

  if (identical(component$kind, "vector")) {
    return(identical(
      as.numeric(length(component$values)),
      as.numeric(expectation$length)
    ))
  }

  if (identical(component$kind, "dense_array")) {
    return(identical(component$shape, as.numeric(unlist(expectation$shape))))
  }

  identical(as.numeric(component$rows), as.numeric(expectation$rows)) &&
    identical(as.numeric(component$columns), as.numeric(expectation$columns))
}

validate_components <- function(components, expected) {
  expected <- require_array(expected, "expected components")

  if (length(components) != length(expected)) {
    abort_category(
      "decoded-integrity",
      paste0(
        "expected ",
        length(expected),
        " components, decoded ",
        length(components)
      )
    )
  }

  for (index in seq_along(components)) {
    expectation <- require_object(expected[[index]], "component expectation")

    if (!component_matches(components[[index]], expectation)) {
      abort_category(
        "decoded-integrity",
        paste0(
          "decoded component '",
          components[[index]]$name,
          "' does not match its expectation"
        )
      )
    }
  }

  invisible(NULL)
}

verification_record <- function(index, dataset, expect) {
  identity <- list(
    source = dataset$source,
    name = dataset$name,
    version = dataset$version
  )

  errata <- index$errata %||% list()
  require_array(errata, "registry errata")
  revoked <- list()

  for (erratum in errata) {
    require_object(erratum, "registry erratum")

    if (
      json_equal(erratum$dataset, identity) &&
        identical(erratum$target$kind, "verification")
    ) {
      revoked[[length(revoked) + 1L]] <- erratum$original
    }
  }

  version <- if (dataset$representation$decoder %in% c("npy", "hdf5")) {
    2L
  } else {
    1L
  }
  records <- require_array(expect$verification, "verification records")

  for (index in rev(seq_along(records))) {
    record <- require_object(records[[index]], "verification record")
    is_revoked <- any(vapply(revoked, json_equal, logical(1), record))

    if (
      identical(record$canonical_form, version) &&
        identical(record$algorithm, "sha256") &&
        !is_revoked
    ) {
      return(record)
    }
  }

  abort_category(
    "unsupported-decoder",
    "no supported decoded-verification record"
  )
}

#' Fetch or Inspect a Dataset
#'
#' Use `fetch_data()` to download a dataset and read it into R. To get the
#' verified source file, use `fetch_artifact()`. The functions `data_info()` and
#' `list_data()` read the registry without fetching the data.
#'
#' @param name a dataset reference such as `"uci:iris"` or `"uci:iris@1"`. For
#'   Datamonger-curated datasets, you can leave out the `datamonger:` prefix.
#' @param source dataset source. Supply this when you give a bare dataset name
#'   from a source other than Datamonger.
#' @param version dataset version. Supply it here or in `name`. If you omit it,
#'   Datamonger uses the registry's default version of the dataset.
#' @param artifact name of the artifact to fetch. You can omit it for datasets
#'   with one artifact.
#' @param registry registry selector. `NULL` uses [active_registry()].
#' @param cache_dir path to the cache. `NULL` uses [datamonger_cache_dir()].
#' @param store_dir path to an artifact store to check before the cache. `NULL`
#'   uses the `DATAMONGER_STORE` environment variable if it is set.
#' @param offline if `TRUE`, use local files only.
#' @param verify_decoded if `TRUE`, check the shape and checksum of the decoded
#'   data. Datamonger always checks the size and SHA-256 of the source files.
#' @param return_info if `TRUE`, return the data together with retrieval
#'   metadata.
#'
#' @details
#' For datasets with predefined splits, the result is a named list in the
#' provider's split order. For example, use `data[["validation"]]` to get the
#' validation split. A split with features only has no response column.
#'
#' Multilabel results include sparse `features` and `response` matrices and a
#' `label_index_base`. Source label `k` maps to column
#' `k - label_index_base + 1`. Sparse label joins return train and test splits
#' with a `document_id` for each row and `label_codes` in response column order.
#' Ranking datasets have class `datamonger_ranking_sparse_dataset` and contain
#' sparse `features`, a relevance vector `response`, and an exact 64-bit
#' `query_id` for each row.
#'
#' If the registry records preprocessing, `data_info()` and `list_data()`
#' include it under `preprocessing`. This field describes separately what the
#' source did and what Datamonger did to prepare the files. Each stage has a
#' status of `"unknown"`, `"none"`, or `"documented"`. Recorded steps retain
#' their order, parameters, and references. The field is `NULL` if the registry
#' has no history. Fetching the data reads the prepared files as they are.
#'
#' @returns
#' `fetch_data()` returns an R object whose form depends on the dataset. Tables
#' are data frames. Sparse features use a row-compressed `Matrix` or a
#' [datamonger_csr_matrix] if a dimension exceeds the integer limit of `Matrix`.
#' Graphs return a `datamonger_graph_dataset` with `directed`, `nodes`, and
#' `edges`. Hypergraphs return a `datamonger_hypergraph_dataset` with
#' `directed`, `nodes`, `hyperedges`, and `incidences`. The topology tables are
#' data frames.
#'
#' An RDS dataset with the `arrays` layout returns a named list of vectors and
#' matrices. NumPy and HDF5 datasets return named lists of R arrays or vectors.
#' Byte arrays use raw values, and signed 64-bit arrays use [datamonger_int64].
#'
#' With `return_info = TRUE`, `fetch_data()` returns a `datamonger_fetch_result`
#' with `data` and `info` elements. `fetch_artifact()` returns the path to the
#' verified source file. `data_info()` returns a `datamonger_data_info` record,
#' and `list_data()` returns a list of these records.
#'
#' @examples
#' cache <- tempfile("datamonger-cache-")
#' registry <- active_registry(project_dir = tempdir())
#' datasets <- list_data(registry = registry, cache_dir = cache, offline = TRUE)
#' length(datasets)
#' data_info("uci:iris", registry = registry, cache_dir = cache, offline = TRUE)
#'
#' \dontrun{
#' # These calls may download the dataset.
#' path <- fetch_artifact("uci:iris", registry = registry, cache_dir = cache)
#' head(fetch_data("uci:iris", registry = registry, cache_dir = cache))
#' }
#' unlink(cache, recursive = TRUE)
#'
#' @rdname data
#' @order 1
#' @export
fetch_data <- function(
  name,
  source = NULL,
  version = NULL,
  registry = NULL,
  cache_dir = NULL,
  offline = FALSE,
  verify_decoded = TRUE,
  return_info = FALSE,
  store_dir = NULL
) {
  reference <- parse_dataset_reference(name, source, version)
  source <- reference$source
  name <- reference$name
  version <- reference$version

  for (argument in c("offline", "verify_decoded", "return_info")) {
    value <- get(argument, inherits = FALSE)

    if (!is_scalar_logical(value)) {
      stop(paste0(argument, " must be TRUE or FALSE"), call. = FALSE)
    }
  }

  registry <- selected_registry(registry)
  store_root <- selected_store(store_dir)
  index <- load_registry(registry, cache_dir, offline, store_root)
  dataset <- resolve_dataset(index, source, name, version)

  citation_info <- citation_metadata(dataset)
  preprocessing <- preprocessing_metadata(dataset)
  setup <- prepare_representation(dataset)

  leased <- list()

  on.exit(
    {
      for (object in leased) {
        release_lock(object$lease)
      }
    },
    add = TRUE
  )

  for (artifact in setup$artifacts) {
    leased[[length(leased) + 1L]] <- retrieve_artifact(
      artifact,
      cache_dir,
      offline,
      store_root
    )
  }

  paths <- vapply(leased, `[[`, character(1), "path")
  decoded <- setup$decode(setup, paths, verify_decoded)

  verification <- "artifact"
  canonical_form <- NULL
  canonical_digest <- NULL

  if (isTRUE(verify_decoded)) {
    expect <- require_object(
      setup$representation$expect,
      "representation expectation"
    )

    validate_components(decoded$components, expect$components)
    record <- verification_record(index, dataset, expect)
    canonical_form <- record$canonical_form
    expected_digest <- require_string(record$digest, "canonical digest")
    canonical_digest <- decoded$canonical_digest

    if (!identical(canonical_digest, expected_digest)) {
      abort_category(
        "decoded-integrity",
        paste0(
          "decoded SHA-256 mismatch: expected ",
          expected_digest,
          ", received ",
          canonical_digest
        )
      )
    }

    verification <- "decoded"
  }

  artifact_digests <- vapply(setup$artifacts, `[[`, character(1), "sha256")
  names(artifact_digests) <- vapply(setup$artifacts, `[[`, character(1), "name")

  info <- structure(
    list(
      dataset_id = paste0(source, ":", name, "@", dataset$version),
      registry_release = registry$release,
      registry_index_sha256 = registry$index_sha256,
      artifact_digests = artifact_digests,
      verification = verification,
      canonical_form = canonical_form,
      canonical_digest = canonical_digest,
      citations = citation_info$citations,
      citation_instructions = citation_info$citation_instructions,
      preprocessing = preprocessing
    ),
    class = "datamonger_fetch_info"
  )

  if (isTRUE(return_info)) {
    return(structure(
      list(data = decoded$data, info = info),
      class = "datamonger_fetch_result"
    ))
  }

  decoded$data
}

artifact_coding <- function(artifact, schema) {
  coding <- artifact$compression
  member <- artifact[["member"]]

  if (identical(coding, "zip")) {
    if (schema >= 11L && is_scalar_character(member) && nzchar(member)) {
      return(paste0("zip:", member))
    }
  } else if (
    is_scalar_character(coding) && coding %in% c("tar.xz", "tar.bz2")
  ) {
    if (schema >= 13L && is_scalar_character(member) && nzchar(member)) {
      if (!dm_supports_tar_members()) {
        abort_category(
          "unsupported-decoder",
          "TAR members require an updated native core"
        )
      }

      return(paste0(coding, ":", member))
    }
  } else if (identical(coding, "xz")) {
    if (schema >= 13L && !("member" %in% names(artifact))) {
      if (!dm_supports_xz_artifacts()) {
        abort_category(
          "unsupported-decoder",
          "XZ artifacts require an updated native core"
        )
      }

      return(coding)
    }
  } else if (
    is_scalar_character(coding) &&
      coding %in% c("none", "gzip", "bzip2") &&
      !("member" %in% names(artifact))
  ) {
    return(coding)
  }

  abort_category(
    "unsupported-decoder",
    "invalid artifact compression or archive member"
  )
}
