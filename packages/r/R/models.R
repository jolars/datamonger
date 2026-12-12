new_registry <- function(
  release,
  index_sha256,
  index_url,
  schema_version = 1L
) {
  structure(
    list(
      release = release,
      index_sha256 = index_sha256,
      index_url = index_url,
      schema_version = schema_version
    ),
    class = "datamonger_registry"
  )
}

#' Print Datamonger Metadata
#'
#' These methods give a short summary of a registry selector, dataset, fetch
#' result, or cache inventory using the fields in the object.
#'
#' @param x a Datamonger metadata object of the class handled by the method.
#' @param ... ignored.
#'
#' @details
#' A registry selector shows the release, index checksum, and URL. The `info`
#' element from `fetch_data(return_info = TRUE)` shows which dataset version was
#' fetched, the registry release, and how the data was verified. Dataset
#' metadata from [data_info()] shows the identifier, title, and release. The
#' result of [cache_info()] shows the path, number of entries, and total size
#' when the cache was inspected.
#'
#' @returns Each print method returns `x` invisibly.
#'
#' @seealso [registry_selector()], [fetch_data()], [data_info()], [cache_info()]
#'
#' @name datamonger_metadata
#' @aliases datamonger_registry
#' @aliases datamonger_fetch_info
#' @aliases datamonger_data_info
#' @aliases datamonger_cache_info
#' @rdname metadata-print
#' @exportS3Method print datamonger_registry
print.datamonger_registry <- function(x, ...) {
  cat(
    "<datamonger_registry>",
    x$release,
    "\n",
    "  index_sha256: ",
    x$index_sha256,
    "\n",
    "  index_url: ",
    x$index_url,
    "\n",
    sep = ""
  )

  invisible(x)
}

#' @rdname metadata-print
#' @exportS3Method print datamonger_fetch_info
print.datamonger_fetch_info <- function(x, ...) {
  cat(
    "<datamonger_fetch_info>",
    x$dataset_id,
    "\n",
    "  registry: ",
    x$registry_release,
    "\n",
    "  verification: ",
    x$verification,
    "\n",
    sep = ""
  )

  invisible(x)
}

#' @rdname metadata-print
#' @exportS3Method print datamonger_data_info
print.datamonger_data_info <- function(x, ...) {
  cat(
    "<datamonger_data_info>",
    x$dataset_id,
    "\n",
    "  ",
    x$title,
    "\n",
    "  registry: ",
    x$registry_release,
    "\n",
    sep = ""
  )

  invisible(x)
}

#' @rdname metadata-print
#' @exportS3Method print datamonger_cache_info
print.datamonger_cache_info <- function(x, ...) {
  cat(
    "<datamonger_cache_info>\n",
    "  location: ",
    x$location,
    "\n",
    "  entries: ",
    length(x$entries),
    "\n",
    "  total_size: ",
    x$total_size,
    " bytes\n",
    sep = ""
  )

  invisible(x)
}
