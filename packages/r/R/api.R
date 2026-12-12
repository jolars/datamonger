.selected_registry <- function(registry) {
  registry %||% active_registry()
}

.selected_cache_dir <- function(cache_dir) {
  datamonger_cache_dir(cache_dir)
}

.dataset_artifacts <- function(dataset) {
  artifacts <- .require_array(dataset$artifacts, "dataset artifacts")
  lapply(artifacts, .require_object, field = "artifact")
}

.select_artifact <- function(dataset, artifact = NULL) {
  artifacts <- .dataset_artifacts(dataset)
  names <- vapply(
    artifacts,
    function(value) .require_string(value$name, "artifact name"),
    character(1)
  )

  if (is.null(artifact)) {
    if (length(artifacts) == 1L) {
      return(artifacts[[1]])
    }
    .dm_abort(
      "datamonger_artifact_selection",
      paste0(
        "artifact name is required; available artifacts: ",
        paste(names, collapse = ", ")
      )
    )
  }

  match <- which(names == artifact)

  if (length(match) != 1L) {
    .dm_abort(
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

.representation_artifacts <- function(dataset, representation, roles) {
  inputs <- .require_object(representation$inputs, "representation inputs")
  if (!identical(sort(names(inputs)), sort(roles))) {
    .abort_category(
      "unsupported-registry",
      paste0(
        "representation inputs must be exactly: ",
        paste(roles, collapse = ", ")
      )
    )
  }

  artifacts <- .dataset_artifacts(dataset)
  artifact_names <- vapply(artifacts, `[[`, character(1), "name")

  lapply(roles, function(role) {
    name <- .require_string(
      inputs[[role]],
      paste0("representation input ", role)
    )
    match <- which(artifact_names == name)

    if (length(match) != 1L) {
      .abort_category(
        "unsupported-registry",
        paste0("representation input refers to unknown artifact '", name, "'")
      )
    }

    artifacts[[match]]
  })
}

.artifact_locations <- function(artifact) {
  name <- .require_string(artifact$name, "artifact name")
  distribution <- .require_string(
    artifact$distribution,
    "artifact distribution"
  )

  if (identical(distribution, "metadata-only")) {
    .abort_category(
      "artifact-unavailable",
      paste0("artifact '", name, "' is metadata-only")
    )
  }

  if (!(distribution %in% c("mirror", "upstream-only"))) {
    .abort_category(
      "unsupported-registry",
      paste0("artifact '", name, "' has unsupported distribution")
    )
  }

  downloads <- .require_array(artifact$downloads, "artifact downloads")

  if (!length(downloads)) {
    .abort_category(
      "unsupported-registry",
      "artifact has no retrieval locations"
    )
  }

  vapply(
    downloads,
    function(download) {
      .require_object(download, "artifact download")
      kind <- .require_string(download$kind, "artifact download kind")

      if (!(kind %in% c("mirror", "upstream"))) {
        .abort_category(
          "unsupported-registry",
          "unsupported artifact download kind"
        )
      }

      url <- .require_string(download$url, "artifact download URL")

      if (!.is_http_url(url)) {
        .abort_category(
          "unsupported-registry",
          "artifact download URL is invalid"
        )
      }

      url
    },
    character(1)
  )
}

.artifact_request <- function(artifact) {
  urls <- .artifact_locations(artifact)
  digest <- .require_string(artifact$sha256, "artifact SHA-256")

  if (!grepl(.sha256_pattern, digest, perl = TRUE)) {
    .abort_category("unsupported-registry", "artifact SHA-256 is invalid")
  }

  list(
    digest = digest,
    size = .require_integer(artifact$size, "artifact size"),
    urls = urls
  )
}

.retrieve_artifact <- function(artifact, cache_dir, offline, store_root = NULL) {
  .retrieve_artifact_object(.artifact_request(artifact), cache_dir, offline, store_root)
}

.retrieve_artifact_object <- function(request, cache_dir, offline, store_root) {
  stored <- .store_artifact(store_root, request$digest, request$size)
  if (!is.null(stored$value)) {
    return(list(path = stored$value, lease = NULL))
  }
  .store_fallback(
    stored$reason,
    .retrieve_cached_object(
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
  reference <- .parse_dataset_reference(name, source, version)
  source <- reference$source
  name <- reference$name
  version <- reference$version
  registry <- .selected_registry(registry)
  store_root <- .selected_store(store_dir)
  index <- .load_registry(registry, cache_dir, offline, store_root)
  dataset <- .resolve_dataset(index, source, name, version)
  leased <- .retrieve_artifact(
    .select_artifact(dataset, artifact),
    cache_dir,
    offline,
    store_root
  )

  .release_lock(leased$lease)

  leased$path
}

.data_info <- function(dataset, registry) {
  representation <- .require_object(
    dataset$representation,
    "dataset representation"
  )

  expect <- .require_object(representation$expect, "representation expectation")
  citation_metadata <- .citation_metadata(dataset)

  structure(
    list(
      dataset_id = paste0(
        dataset$source,
        ":",
        dataset$name,
        "@",
        dataset$version
      ),
      source = .require_string(dataset$source, "dataset source"),
      name = .require_string(dataset$name, "dataset name"),
      version = .require_string(dataset$version, "dataset version"),
      registry_release = registry$release,
      registry_index_sha256 = registry$index_sha256,
      title = .require_string(dataset$title, "dataset title"),
      description = .require_string(dataset$description, "dataset description"),
      modality = .require_string(dataset$modality, "dataset modality"),
      provenance = .require_object(dataset$provenance, "dataset provenance"),
      license = .require_object(dataset$license, "dataset license"),
      artifacts = .dataset_artifacts(dataset),
      representation = representation,
      expected_components = .require_array(
        expect$components,
        "expected components"
      ),
      verification_records = .require_array(
        expect$verification,
        "verification records"
      ),
      related = dataset$related %||% list(),
      tasks = dataset$tasks %||% list(),
      citations = citation_metadata$citations,
      citation_instructions = citation_metadata$citation_instructions,
      preprocessing = .preprocessing_metadata(dataset)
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
  reference <- .parse_dataset_reference(name, source, version)
  source <- reference$source
  name <- reference$name
  version <- reference$version
  registry <- .selected_registry(registry)
  store_root <- .selected_store(store_dir)
  index <- .load_registry(registry, cache_dir, offline, store_root)

  .data_info(.resolve_dataset(index, source, name, version), registry)
}

#' @rdname data
#' @export
list_data <- function(
  registry = NULL,
  cache_dir = NULL,
  offline = FALSE,
  store_dir = NULL
) {
  registry <- .selected_registry(registry)
  store_root <- .selected_store(store_dir)
  index <- .load_registry(registry, cache_dir, offline, store_root)

  lapply(index$datasets, function(dataset) {
    source <- .require_string(dataset$source, "dataset source")
    name <- .require_string(dataset$name, "dataset name")
    version <- .require_string(dataset$version, "dataset version")
    .data_info(.resolve_dataset(index, source, name, version), registry)
  })
}

.component_matches <- function(component, expectation) {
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

.validate_components <- function(components, expected) {
  expected <- .require_array(expected, "expected components")

  if (length(components) != length(expected)) {
    .abort_category(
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
    expectation <- .require_object(expected[[index]], "component expectation")

    if (!.component_matches(components[[index]], expectation)) {
      .abort_category(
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

.verification_record <- function(index, dataset, expect) {
  identity <- list(
    source = dataset$source,
    name = dataset$name,
    version = dataset$version
  )

  errata <- index$errata %||% list()
  .require_array(errata, "registry errata")
  revoked <- list()

  for (erratum in errata) {
    .require_object(erratum, "registry erratum")
    if (
      .json_equal(erratum$dataset, identity) &&
        identical(erratum$target$kind, "verification")
    ) {
      revoked[[length(revoked) + 1L]] <- erratum$original
    }
  }

  version <- if (dataset$representation$decoder %in% c("npy", "hdf5")) 2L else 1L
  records <- .require_array(expect$verification, "verification records")

  for (index in rev(seq_along(records))) {
    record <- .require_object(records[[index]], "verification record")
    is_revoked <- any(vapply(revoked, .json_equal, logical(1), record))

    if (
      identical(record$canonical_form, version) &&
        identical(record$algorithm, "sha256") &&
        !is_revoked
    ) {
      return(record)
    }
  }

  .abort_category(
    "unsupported-decoder",
    "no supported decoded-verification record"
  )
}

.validate_representation <- function(dataset) {
  representation <- .require_object(
    dataset$representation,
    "dataset representation"
  )

  decoder <- representation$decoder
  if (decoder %in% c("npy", "hdf5")) {
    return(.array_setup(dataset, representation, decoder))
  }
  if (decoder %in% c("xlsx", "parquet", "geo-table", "sparse-arff")) {
    return(.file_table_setup(dataset, representation))
  }
  if (identical(decoder, "rds") || identical(decoder, "rdata")) {
    return(.rds_setup(dataset, representation))
  }
  if (decoder %in% c("graph-tables", "hif", "ahorn")) {
    return(.graph_setup(dataset, representation))
  }

  if (identical(decoder, "dense-text-splits")) {
    return(.dense_text_setup(dataset, representation))
  }

  if (identical(decoder, "sparse-label-join")) {
    return(.sparse_label_setup(dataset, representation))
  }

  if (identical(decoder, "named-splits")) {
    if (identical(representation$decoder_version, 2L)) {
      recipe <- .row_split_recipe(representation, dataset$schema_version)
      child <- dataset
      child$representation <- recipe$table
      table <- .validate_representation(child)
      .validate_delimited_options(table$options, recipe$table$decoder_version)
      return(list(
        representation = representation,
        decoder = decoder,
        ranges = recipe$ranges,
        table = table,
        artifacts = table$artifacts
      ))
    }

    if (!(dataset$schema_version %in% 4:15)) {
      .abort_category(
        "unsupported-decoder",
        "named-splits requires manifest schema 4"
      )
    }
    recipes <- .split_recipes(representation)
    children <- lapply(recipes, function(recipe) {
      child <- dataset
      child$representation <- list(
        decoder = recipe$decoder,
        decoder_version = recipe$decoder_version,
        inputs = list(data = representation$inputs[[recipe$name]]),
        options = recipe$options
      )
      .validate_representation(child)
    })
    return(list(
      representation = representation,
      decoder = decoder,
      options = representation$options,
      children = children,
      artifacts = unlist(lapply(children, `[[`, "artifacts"), recursive = FALSE)
    ))
  }

  decoder_version <- representation$decoder_version
  supported_versions <- if (identical(decoder, "delimited-text")) {
    1:4
  } else if (decoder %in% c("libsvm", "libsvm-split")) {
    1:3
  } else {
    1:2
  }
  if (
    !is.integer(decoder_version) ||
      length(decoder_version) != 1L ||
      !(decoder_version %in% supported_versions) ||
      !(decoder %in%
        c(
          "delimited-text",
          "libsvm",
          "libsvm-split",
          "libsvm-multilabel",
          "svmlight-ranking"
        ))
  ) {
    .abort_category(
      "unsupported-decoder",
      "unsupported decoder or version"
    )
  }

  if (
    identical(decoder_version, 3L) &&
      identical(decoder, "delimited-text") &&
      !(dataset$schema_version %in% 10:15)
  ) {
    .abort_category(
      "unsupported-decoder",
      "delimited-text version 3 requires manifest schema 10"
    )
  }

  if (identical(decoder_version, 4L)) {
    if (!(dataset$schema_version %in% 13:15)) {
      .abort_category(
        "unsupported-decoder",
        "delimited-text version 4 requires manifest schema 13"
      )
    }
    if (!dm_supports_delimited_v4()) {
      .abort_category(
        "unsupported-decoder",
        "delimited-text version 4 requires an updated native decoder"
      )
    }
  }

  if (
    identical(decoder_version, 2L) &&
      !(dataset$schema_version %in% 5:15)
  ) {
    .abort_category(
      "unsupported-decoder",
      "decoder version 2 requires manifest schema 5 or later"
    )
  }

  if (
    identical(decoder_version, 2L) &&
      !identical(decoder, "delimited-text") &&
      !dm_supports_libsvm_v2()
  ) {
    .abort_category(
      "unsupported-decoder",
      "LIBSVM v2 requires the updated native core"
    )
  }

  if (identical(decoder_version, 3L) && decoder %in% c("libsvm", "libsvm-split")) {
    if (!(dataset$schema_version %in% 13:15)) {
      .abort_category("unsupported-decoder", "LIBSVM v3 requires manifest schema 13")
    }
    if (!dm_supports_libsvm_v3()) {
      .abort_category("unsupported-decoder", "LIBSVM v3 requires the updated native core")
    }
  }

  if (identical(decoder, "svmlight-ranking")) {
    if (
      !identical(decoder_version, 1L) ||
        !(dataset$schema_version %in% 7:15)
    ) {
      .abort_category(
        "unsupported-decoder",
        "SVMLight ranking requires manifest schema 7 and decoder version 1"
      )
    }
    if (!dm_supports_svmlight_ranking()) {
      .abort_category(
        "unsupported-decoder",
        "SVMLight ranking requires an updated native core"
      )
    }
  }
  if (identical(decoder, "libsvm-multilabel")) {
    if (
      !identical(decoder_version, 1L) ||
        !(dataset$schema_version %in% 6:15)
    ) {
      .abort_category(
        "unsupported-decoder",
        "multilabel LIBSVM version 1 requires manifest schema 6"
      )
    }
    if (!dm_supports_libsvm_multilabel()) {
      .abort_category(
        "unsupported-decoder",
        "multilabel LIBSVM requires an updated native core"
      )
    }
  }

  roles <- if (identical(decoder, "libsvm-split")) {
    c("train", "test")
  } else {
    "data"
  }

  artifacts <- .representation_artifacts(dataset, representation, roles)
  options <- .require_object(representation$options, "representation options")
  compressions <- vapply(
    artifacts,
    function(artifact) {
      .artifact_coding(artifact, dataset$schema_version)
    },
    character(1)
  )

  formats <- vapply(
    artifacts,
    function(artifact) .require_string(artifact$format, "artifact format"),
    character(1)
  )

  if (identical(decoder, "delimited-text")) {
    if (decoder_version == 4L && !identical(formats[[1]], "tsv")) {
      .abort_category(
        "unsupported-decoder",
        "delimited-text version 4 requires a TSV artifact"
      )
    }
    if (!(formats[[1]] %in% c("csv", "tsv"))) {
      .abort_category(
        "unsupported-decoder",
        "delimited-text requires CSV or TSV"
      )
    }
    delimiters <- if (identical(formats[[1]], "csv")) "," else "\t"
    if (
      identical(formats[[1]], "csv") &&
      decoder_version >= 2L
    ) {
      delimiters <- c(",", ";")
    }
    if (
      !.is_scalar_character(options$delimiter) ||
        !(options$delimiter %in% delimiters)
    ) {
      .abort_category(
        "unsupported-decoder",
        "artifact format and delimiter disagree"
      )
    }
  } else if (!all((formats %in% c("libsvm", "svmlight")))) {
    .abort_category(
      "unsupported-decoder",
      "LIBSVM decoder requires LIBSVM or SVMLight"
    )
  }

  list(
    representation = representation,
    decoder = decoder,
    artifacts = artifacts,
    options = options,
    compressions = compressions
  )
}

#' Retrieve or Inspect Registered Data
#'
#' Resolve a dataset within one strongly selected registry. Artifact size and
#' SHA-256 verification cannot be disabled. Decoded verification is enabled by
#' default and may be disabled only explicitly.
#'
#' @param name A dataset reference in `source:name` or `source:name@version`
#'   form. You can drop the `datamonger:` prefix for curated datasets.
#' @param source An explicit dataset source. Supply it with a bare dataset name.
#' @param version An exact version. Omit it when the reference embeds a version,
#'   even if the values would agree. If neither form supplies a version, resolve
#'   the registry default.
#' @param artifact An artifact name. It may be omitted for a single-artifact
#'   dataset.
#' @param registry A strong selector, or `NULL` for the active selector.
#' @param cache_dir An explicit cache path, or `NULL` for the platform default.
#' @param store_dir A portable artifact store to check before the cache.
#'   Defaults to the value of `DATAMONGER_STORE` when set.
#' @param offline Whether to forbid all network access.
#' @param verify_decoded Whether to verify expected shape and canonical digest.
#' @param return_info Whether to return reproducibility metadata with the data.
#' @details
#' Named splits use manifest schema 4. Access them with `data[["validation"]]`.
#' Each value is a table or sparse dataset, and a feature-only test table has no
#' response column. Split names and row membership are preserved exactly.
#'
#' Multilabel results have sparse `features` and `response` matrices and a
#' `label_index_base`. Source label `k` maps to column
#' `k - label_index_base + 1`.
#'
#' Sparse label joins return named train and test splits. Each split also
#' contains the row-aligned `document_id` vector and the `label_codes` vector
#' in response column order.
#'
#' Ranking results have class `datamonger_ranking_sparse_dataset` and contain
#' sparse `features`, a relevance vector `response`, and a row-aligned int64
#' vector `query_id`.
#'
#' Metadata records expose `preprocessing` when recorded in a version 3
#' registry. Upstream processing and Datamonger preparation have separate
#' stages, with status `unknown`, `none`, or `documented`. Known steps retain
#' their order, string parameters, and evidence references. Missing history is
#' `NULL`. These records describe the registered artifacts; fetching does not
#' apply the transformations.
#'
#' Graphs return a `datamonger_graph_dataset` with `directed`, `nodes`, and
#' `edges`. A `datamonger_hypergraph_dataset` has `directed`, `nodes`,
#' `hyperedges`, and `incidences`. Each topology table is a data frame.
#'
#' @returns
#' `fetch_data()` returns a graph, hypergraph, data frame, Datamonger sparse
#' result, or `datamonger_dataset_splits` named list in provider split order.
#' An RDS recipe with the `arrays` layout returns a named list of
#' vectors and matrices.
#' NumPy and HDF5 recipes return a named list of native arrays or vectors.
#' Byte arrays use raw values, and signed 64-bit arrays use the exact
#' `datamonger_int64` type. With `return_info = TRUE`, the function returns a
#' `datamonger_fetch_result`.
#' `fetch_artifact()` returns the path to the verified artifact. Metadata
#' functions return one or a list of `datamonger_data_info` records. Sparse
#' features use a row-compressed `Matrix` or an exact `datamonger_csr_matrix`
#' when a declared dimension exceeds the `Matrix` integer limit.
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
  reference <- .parse_dataset_reference(name, source, version)
  source <- reference$source
  name <- reference$name
  version <- reference$version

  for (argument in c("offline", "verify_decoded", "return_info")) {
    value <- get(argument, inherits = FALSE)
    if (!.is_scalar_logical(value)) {
      stop(paste0(argument, " must be TRUE or FALSE"), call. = FALSE)
    }
  }

  registry <- .selected_registry(registry)
  store_root <- .selected_store(store_dir)
  index <- .load_registry(registry, cache_dir, offline, store_root)
  dataset <- .resolve_dataset(index, source, name, version)
  citation_metadata <- .citation_metadata(dataset)
  preprocessing <- .preprocessing_metadata(dataset)
  setup <- .validate_representation(dataset)

  leased <- list()

  on.exit(
    {
      for (object in leased) {
        .release_lock(object$lease)
      }
    },
    add = TRUE
  )

  for (artifact in setup$artifacts) {
    leased[[length(leased) + 1L]] <- .retrieve_artifact(
      artifact,
      cache_dir,
      offline,
      store_root
    )
  }
  paths <- vapply(leased, `[[`, character(1), "path")
  decoded <- .decode_setup(setup, paths, verify_decoded)

  verification <- "artifact"
  canonical_form <- NULL
  canonical_digest <- NULL

  if (isTRUE(verify_decoded)) {
    expect <- .require_object(
      setup$representation$expect,
      "representation expectation"
    )

    .validate_components(decoded$components, expect$components)
    record <- .verification_record(index, dataset, expect)
    canonical_form <- record$canonical_form
    expected_digest <- .require_string(record$digest, "canonical digest")
    canonical_digest <- decoded$canonical_digest

    if (!identical(canonical_digest, expected_digest)) {
      .abort_category(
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
      citations = citation_metadata$citations,
      citation_instructions = citation_metadata$citation_instructions,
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


.artifact_coding <- function(artifact, schema) {
  coding <- artifact$compression
  member <- artifact[["member"]]
  if (identical(coding, "zip")) {
    if (schema %in% 11:15 && .is_scalar_character(member) && nzchar(member)) {
      return(paste0("zip:", member))
    }
  } else if (.is_scalar_character(coding) && coding %in% c("tar.xz", "tar.bz2")) {
    if (schema %in% 13:15 && .is_scalar_character(member) && nzchar(member)) {
      if (!dm_supports_tar_members()) {
        .abort_category("unsupported-decoder", "TAR members require an updated native core")
      }
      return(paste0(coding, ":", member))
    }
  } else if (identical(coding, "xz")) {
    if (schema %in% 13:15 && !("member" %in% names(artifact))) {
      if (!dm_supports_xz_artifacts()) {
        .abort_category("unsupported-decoder", "XZ artifacts require an updated native core")
      }
      return(coding)
    }
  } else if (.is_scalar_character(coding) &&
             coding %in% c("none", "gzip", "bzip2") &&
             !("member" %in% names(artifact))) {
    return(coding)
  }
  .abort_category("unsupported-decoder", "invalid artifact compression or archive member")
}
