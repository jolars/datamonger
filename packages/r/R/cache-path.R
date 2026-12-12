#' Manage the Download Cache
#'
#' Datamonger keeps downloaded files so that later calls can reuse them. Use
#' `datamonger_cache_dir()` to find the cache, `cache_info()` to see what it
#' contains, and `cache_clean()` to remove files you no longer need. The default
#' location comes from [tools::R_user_dir()].
#'
#' @param cache_dir path to the cache. Use `NULL` for the default location.
#' @param dataset dataset to clean, given as `source:name@version`.
#' @param older_than minimum age of files to remove, as a nonnegative `difftime`
#'   or a number of seconds.
#'
#' @returns
#' `datamonger_cache_dir()` returns the path without creating the directory.
#' `cache_info()` returns the files in the cache and their total size.
#' `cache_clean()` returns the files it removed or skipped and the number of
#' bytes freed. Files that are in use are skipped.
#'
#' @examples
#' cache <- datamonger_cache_dir(tempfile("datamonger-cache-"))
#' dir.create(cache)
#' cache_info(cache_dir = cache)
#' cache_clean(cache_dir = cache)
#' unlink(cache, recursive = TRUE)
#'
#' @rdname cache
#' @order 1
#' @export
datamonger_cache_dir <- function(cache_dir = NULL) {
  if (!is.null(cache_dir)) {
    return(path.expand(cache_dir))
  }

  file.path(tools::R_user_dir("datamonger", "cache"), "r")
}
