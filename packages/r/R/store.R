selected_store <- function(store_dir) {
  if (is.null(store_dir)) {
    store_dir <- Sys.getenv("DATAMONGER_STORE")

    if (!nzchar(store_dir)) {
      return(NULL)
    }
  }

  if (!is_scalar_character(store_dir) || !nzchar(store_dir)) {
    abort_category("cache", "store_dir must name a directory")
  }

  path <- path.expand(store_dir)
  searchable <- .Platform$OS.type == "windows" || file.access(path, 1L) == 0L

  if (!dir.exists(path) || !searchable) {
    abort_category("cache", paste0("cannot access artifact store ", path))
  }

  normalizePath(path, winslash = "/", mustWork = TRUE)
}

store_path <- function(root, namespace, digest) {
  file.path(root, "store-v1", namespace, "sha256", digest)
}

bundled_store <- function() {
  root <- system.file("extdata", "objects", package = "datamonger")

  if (nzchar(root)) root else NULL
}

probe_store <- function(root, namespace, digest, verify) {
  if (is.null(root)) {
    return(list(value = NULL, reason = NULL, missing = TRUE))
  }

  probe_store_file(store_path(root, namespace, digest), verify)
}

probe_store_file <- function(path, verify) {
  status <- dm_store_file_status(enc2utf8(path))

  if (status != "file") {
    return(list(
      value = NULL,
      reason = paste0(
        "store object ",
        path,
        ": ",
        if (status == "directory") "expected a regular file" else status
      ),
      missing = status == "missing"
    ))
  }

  result <- tryCatch(
    list(value = verify(path), reason = NULL, missing = FALSE),
    datamonger_error = function(error) {
      list(
        value = NULL,
        reason = paste0(
          "cannot read store object ",
          path,
          ": ",
          conditionMessage(error)
        ),
        missing = FALSE
      )
    }
  )

  if (is.null(result$value) && is.null(result$reason)) {
    result$reason <- paste0(
      "store object ",
      path,
      " failed size or SHA-256 verification"
    )
  }

  result
}

store_index <- function(root, digest) {
  probe_store(root, "indexes", digest, function(path) {
    bytes <- read_raw(path)

    if (identical(sha256_raw(bytes), digest)) bytes else NULL
  })
}

store_artifact <- function(root, digest, size) {
  probe_store(root, "artifacts", digest, function(path) {
    if (matches_cache_object(path, digest, size)) path else NULL
  })
}

store_fallback <- function(reason, expression) {
  tryCatch(
    expression,
    datamonger_error = function(error) {
      if (!is.null(reason)) {
        error$message <- paste0(conditionMessage(error), "\n", reason)
      }

      stop(error)
    }
  )
}

stage_present <- function(result) {
  if (!is.null(result$value)) {
    return(TRUE)
  }

  if (!result$missing) {
    abort_category("cache", result$reason)
  }

  FALSE
}

stage_namespace <- function(root, namespace, create = FALSE) {
  path <- root

  for (component in c("store-v1", namespace, "sha256")) {
    path <- file.path(path, component)
    status <- dm_store_file_status(enc2utf8(path))

    if (status == "missing") {
      if (!create) {
        return(invisible(NULL))
      }

      dir.create(path, showWarnings = FALSE)
      status <- dm_store_file_status(enc2utf8(path))
    }

    if (status != "directory") {
      abort_category(
        "cache",
        paste0("expected a real directory in staging destination at ", path)
      )
    }
  }

  invisible(NULL)
}

publish_store_object <- function(target, digest, size, write, probe) {
  temporary <- tempfile(".stage-", tmpdir = dirname(target))
  on.exit(unlink(temporary), add = TRUE)
  write(temporary)

  if (!matches_cache_object(temporary, digest, size)) {
    abort_category(
      "cache",
      paste0("staged copy failed verification for ", target)
    )
  }

  if (isTRUE(suppressWarnings(file.link(temporary, target)))) {
    return(TRUE)
  }

  if (stage_present(probe())) {
    return(FALSE)
  }

  abort_category(
    "cache",
    paste0("cannot publish store object with a hard link: ", target)
  )
}

stage_artifact <- function(request, into, store_root, cache_dir, offline) {
  probe <- function() {
    store_artifact(into, request$digest, request$size)
  }

  if (stage_present(probe())) {
    return(FALSE)
  }

  object <- retrieve_artifact_object(request, cache_dir, offline, store_root)
  on.exit(release_lock(object$lease), add = TRUE)
  stage_namespace(into, "artifacts", create = TRUE)
  publish_store_object(
    store_path(into, "artifacts", request$digest),
    request$digest,
    request$size,
    function(path) {
      if (!isTRUE(file.copy(object$path, path, copy.mode = FALSE))) {
        abort_category(
          "cache",
          paste0("cannot copy store artifact from ", object$path)
        )
      }
    },
    probe
  )
}

#' Prepare an Artifact Store
#'
#' Use `stage_data()` to gather the registry index and source files for the
#' datasets you plan to use. You can then point [fetch_data()] at this directory
#' on another machine or when working offline. Run `stage_data()` again to add
#' datasets to the same store.
#'
#' @param refs character vector of dataset references with explicit versions.
#' @param into destination directory for the store.
#' @param store_dir path to a source store to reuse. `NULL` uses
#'   `DATAMONGER_STORE` if it is set.
#' @param registry registry selector. `NULL` uses [active_registry()].
#' @param cache_dir path to the cache. `NULL` uses [datamonger_cache_dir()].
#' @param offline if `TRUE`, use local files only.
#' @param artifacts names of the source files to copy. Use this with one dataset
#'   reference. By default, Datamonger copies the inputs needed to decode each
#'   dataset.
#'
#' @returns
#' Invisibly, a list with `destination`, `registry`, `dataset_ids`,
#' `artifacts_added`, and `artifacts_reused`.
#'
#' @seealso [fetch_data()], [registry_selector()]
#' @export
stage_data <- function(
  refs,
  into,
  store_dir = NULL,
  registry = NULL,
  cache_dir = NULL,
  offline = FALSE,
  artifacts = NULL
) {
  if (!is.character(refs) || !length(refs) || anyNA(refs)) {
    stop("refs must contain versioned dataset references", call. = FALSE)
  }

  if (!is_scalar_character(into) || !nzchar(into)) {
    stop("into must name a directory", call. = FALSE)
  }

  if (!is_scalar_logical(offline)) {
    stop("offline must be TRUE or FALSE", call. = FALSE)
  }

  if (
    !is.null(artifacts) &&
      (length(refs) != 1L ||
        !is.character(artifacts) ||
        !length(artifacts) ||
        anyNA(artifacts) ||
        any(!nzchar(artifacts)))
  ) {
    stop(
      "artifacts must contain artifact names for a single dataset reference",
      call. = FALSE
    )
  }

  references <- lapply(
    refs,
    parse_dataset_reference,
    source = NULL,
    version = NULL
  )

  if (any(vapply(references, function(ref) is.null(ref$version), logical(1)))) {
    abort_category(
      "unknown-dataset",
      "staging requires explicit dataset versions"
    )
  }

  registry <- selected_registry(registry)
  validate_registry(registry)
  create_directory(path.expand(into))
  into <- selected_store(into)
  delayedAssign("store_root", selected_store(store_dir))
  stage_namespace(into, "indexes")
  stage_namespace(into, "artifacts")

  probe_index <- function() {
    store_index(into, registry$index_sha256)
  }
  stored <- probe_index()
  has_index <- stage_present(stored)
  contents <- if (has_index) {
    stored$value
  } else {
    registry_bytes(registry, cache_dir, offline, store_root)
  }
  index <- parse_registry_index(contents, registry)
  datasets <- lapply(references, function(ref) {
    resolve_dataset(index, ref$source, ref$name, ref$version)
  })
  dataset_ids <- unique(vapply(
    datasets,
    function(dataset) {
      paste0(dataset$source, ":", dataset$name, "@", dataset$version)
    },
    character(1)
  ))
  requests <- stage_requests(datasets, artifacts)

  if (!has_index) {
    stage_namespace(into, "indexes", create = TRUE)
    publish_store_object(
      store_path(into, "indexes", registry$index_sha256),
      registry$index_sha256,
      length(contents),
      function(path) write_raw(contents, path),
      probe_index
    )
  }

  added <- vapply(
    requests,
    stage_artifact,
    logical(1),
    into = into,
    store_root = store_root,
    cache_dir = cache_dir,
    offline = offline
  )

  invisible(list(
    destination = into,
    registry = registry,
    dataset_ids = dataset_ids,
    artifacts_added = sum(added),
    artifacts_reused = sum(!added)
  ))
}

stage_requests <- function(datasets, artifacts) {
  requests <- list()

  for (dataset in datasets) {
    selected <- if (is.null(artifacts)) {
      representation <- require_object(
        dataset$representation,
        "dataset representation"
      )
      inputs <- require_object(representation$inputs, "representation inputs")
      representation_artifacts(dataset, representation, names(inputs))
    } else {
      lapply(artifacts, function(name) select_artifact(dataset, name))
    }

    for (artifact in selected) {
      request <- artifact_request(artifact)
      existing <- requests[[request$digest]]

      if (is.null(existing)) {
        requests[[request$digest]] <- request
      } else {
        if (existing$size != request$size) {
          abort_category(
            "unsupported-registry",
            "conflicting sizes for the same SHA-256"
          )
        }

        requests[[request$digest]]$urls <- unique(c(
          existing$urls,
          request$urls
        ))
      }
    }
  }

  requests
}
