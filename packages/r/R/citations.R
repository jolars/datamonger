citation_metadata <- function(dataset) {
  provenance <- require_object(dataset$provenance %||% list(), "provenance")
  fields <- names(provenance)
  fail <- function(message) {
    abort_category("unsupported-registry", message)
  }

  nonempty <- function(value, field) {
    value <- require_string(value, field)

    if (!nzchar(value)) fail(paste0(field, " must not be empty"))

    value
  }

  if (all(c("citation", "citations") %in% fields)) {
    fail("provenance cannot contain citation and citations")
  }

  if (
    identical(dataset$schema_version, 1L) &&
      any(c("citations", "citation_instructions") %in% fields)
  ) {
    fail("multiple citations require manifest schema 2")
  }

  instructions <- if ("citation_instructions" %in% fields) {
    nonempty(provenance$citation_instructions, "citation instructions")
  } else {
    NULL
  }

  if ("citation" %in% fields) {
    records <- list(list(citation = nonempty(provenance$citation, "citation")))
  } else {
    records <- if ("citations" %in% fields) {
      require_array(provenance$citations, "citations")
    } else {
      list()
    }

    for (record in records) {
      require_object(record, "citation record")

      if (
        length(setdiff(
          names(record),
          c("citation", "role", "note", "recommended")
        ))
      ) {
        fail("unknown citation record field")
      }

      nonempty(record$citation, "citation")

      if (
        "role" %in% names(record) &&
          !(nonempty(record$role, "citation role") %in%
            c("dataset", "paper", "collection"))
      ) {
        fail("unsupported citation role")
      }

      if ("note" %in% names(record)) {
        nonempty(record$note, "citation note")
      }

      if (
        "recommended" %in% names(record) &&
          !is_scalar_logical(record$recommended)
      ) {
        fail("citation recommended must be a boolean")
      }
    }
  }

  list(citations = records, citation_instructions = instructions)
}

#' Get References for a Dataset
#'
#' Use `cite_data()` to get the references recorded for a dataset in the
#' registry. This only reads the registry, so you can cite a dataset before
#' downloading it.
#'
#' @param name a dataset reference such as `"uci:iris"` or `"uci:iris@1"`. For
#'   Datamonger-curated datasets, you can leave out the `datamonger:` prefix.
#' @param source dataset source, supplied with a bare dataset name.
#' @param version dataset version. Supply it here or in `name`. If you omit it,
#'   Datamonger uses the registry's default version of the dataset.
#' @param registry registry selector. `NULL` uses [active_registry()].
#' @param cache_dir path to the cache. `NULL` uses [datamonger_cache_dir()].
#' @param offline if `TRUE`, use local files only.
#' @param store_dir path to an artifact store. `NULL` uses `DATAMONGER_STORE` if
#'   set.
#' @param include_all if `TRUE`, include every recorded reference.
#' @param format `"text"` for text you can print with [cat()], or `"records"`
#'   for a list you can work with in R.
#'
#' @details
#' By default, `cite_data()` returns the references the source recommends. If
#' the source does not say which references to use, it returns all of them. If
#' the source explicitly marks references and recommends none, the selection is
#' empty. A reference can describe a dataset, paper, or collection. That label
#' does not determine whether the reference is recommended.
#'
#' You can also find all the references and instructions in the `citations` and
#' `citation_instructions` fields of [data_info()] and in the `info` element
#' from `fetch_data(return_info = TRUE)`.
#'
#' @returns
#' A character string with the selected references and any upstream citation
#' instructions, or a list of reference records. With no citation metadata, the
#' text output says so and the records output is an empty list.
#'
#' @seealso [data_info()], [fetch_data()]
#'
#' @examples
#' cat(cite_data(
#'   "uci:iris",
#'   registry = active_registry(tempdir()),
#'   cache_dir = tempfile("datamonger-cache-"),
#'   offline = TRUE
#' ))
#'
#' @rdname cite-data
#' @export
cite_data <- function(
  name,
  source = NULL,
  version = NULL,
  registry = NULL,
  cache_dir = NULL,
  offline = FALSE,
  include_all = FALSE,
  format = "text",
  store_dir = NULL
) {
  if (!is_scalar_logical(include_all)) {
    stop("include_all must be TRUE or FALSE", call. = FALSE)
  }

  if (
    !is.character(format) ||
      length(format) != 1L ||
      is.na(format) ||
      !(format %in% c("text", "records"))
  ) {
    stop("format must be 'text' or 'records'", call. = FALSE)
  }

  info <- data_info(
    name,
    source,
    version,
    registry,
    cache_dir,
    offline,
    store_dir
  )
  records <- info$citations
  known <- any(vapply(
    records,
    function(x) "recommended" %in% names(x),
    logical(1)
  ))
  selected <- if (include_all || !known) {
    records
  } else {
    Filter(function(x) isTRUE(x$recommended), records)
  }

  if (identical(format, "records")) {
    return(selected)
  }

  paragraphs <- info$citation_instructions %||% character()

  if (!length(records)) {
    paragraphs <- c(paragraphs, "No citation metadata is recorded.")
  } else if (!known) {
    paragraphs <- c(
      paragraphs,
      "No upstream citation recommendation is recorded."
    )
  } else if (!length(selected)) {
    paragraphs <- c(paragraphs, "No references are marked as recommended.")
  }

  for (record in selected) {
    role <- if (is.null(record$role)) "" else paste0("[", record$role, "] ")
    text <- paste0(role, record$citation)

    if (!is.null(record$note)) {
      text <- paste0(text, "\n", record$note)
    }

    paragraphs <- c(paragraphs, text)
  }

  paste(paragraphs, collapse = "\n\n")
}
