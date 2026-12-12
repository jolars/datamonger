prepare_representation <- function(dataset) {
  representation <- require_object(
    dataset$representation,
    "dataset representation"
  )
  decoder <- representation[["decoder"]]
  prepare <- if (is_scalar_character(decoder)) {
    switch(
      decoder,
      npy = ,
      hdf5 = array_setup,
      xlsx = ,
      parquet = ,
      `geo-table` = ,
      `sparse-arff` = file_table_setup,
      rds = ,
      rdata = rds_setup,
      `graph-tables` = ,
      hif = ,
      ahorn = graph_setup,
      `dense-text-splits` = dense_text_setup,
      `sparse-label-join` = sparse_label_setup,
      `named-splits` = named_splits_setup,
      `delimited-text` = delimited_setup,
      libsvm = ,
      `libsvm-split` = ,
      `libsvm-multilabel` = ,
      `svmlight-ranking` = libsvm_setup
    )
  }

  if (is.null(prepare)) {
    abort_category("unsupported-decoder", "unsupported decoder or version")
  }

  prepare(dataset, representation)
}

new_int64 <- function(values, valid = !is.na(values)) {
  values[!valid] <- NA_character_
  structure(values, class = c("datamonger_int64", "character"))
}

parse_binary64 <- function(value) {
  result <- dm_parse_binary64(value)

  if (is.null(result$category)) result$value else NULL
}

#' Display 64-bit Integers
#'
#' Datamonger uses the `datamonger_int64` class for signed 64-bit integers. The
#' values are stored as decimal strings to preserve all their digits, including
#' for integers outside the exact range of R's double type.
#'
#' @param x a `datamonger_int64` vector returned in decoded data.
#' @param ... arguments passed to the default print method. The method sets
#'   `quote = FALSE`. The format method ignores these arguments.
#'
#' @returns
#' `format()` returns the underlying character vector, with missing values
#' represented by `NA_character_`. `print()` displays the values without
#' quotation marks and returns `x` invisibly.
#'
#' @seealso [fetch_data()]
#'
#' @name datamonger_int64
#' @rdname int64
#' @exportS3Method format datamonger_int64
format.datamonger_int64 <- function(x, ...) {
  unclass(x)
}

#' @rdname int64
#' @exportS3Method print datamonger_int64
print.datamonger_int64 <- function(x, ...) {
  print(format(x), quote = FALSE, ...)
  invisible(x)
}

vector_component <- function(name, type, values, valid) {
  structure(
    list(
      name = name,
      kind = "vector",
      logical_type = type,
      values = values,
      valid = as.logical(valid)
    ),
    class = "datamonger_logical_component"
  )
}

sparse_component <- function(
  name,
  rows,
  columns,
  row_offsets,
  column_indices,
  values
) {
  structure(
    list(
      name = name,
      kind = "sparse_matrix",
      logical_type = "float64",
      rows = rows,
      columns = columns,
      row_offsets = row_offsets,
      column_indices = column_indices,
      values = values
    ),
    class = "datamonger_logical_component"
  )
}

native_sparse_matrix <- function(
  rows,
  columns,
  row_offsets,
  column_indices,
  values
) {
  if (
    rows <= .Machine$integer.max &&
      columns <= .Machine$integer.max &&
      length(values) <= .Machine$integer.max
  ) {
    return(Matrix::sparseMatrix(
      p = as.integer(row_offsets),
      j = as.integer(column_indices),
      x = values,
      dims = c(rows, columns),
      index1 = FALSE,
      repr = "R"
    ))
  }

  structure(
    list(
      rows = rows,
      columns = columns,
      row_offsets = row_offsets,
      column_indices = column_indices,
      values = values
    ),
    class = "datamonger_csr_matrix"
  )
}

#' Inspect a Large Sparse Matrix
#'
#' Datamonger usually returns sparse features as a row-compressed `Matrix`. If a
#' dimension exceeds the integer limit of `Matrix`, it returns a
#' `datamonger_csr_matrix`. Use `dim()` to get its dimensions or `print()` for a
#' short summary. Neither operation constructs a dense matrix.
#'
#' @param x a `datamonger_csr_matrix` returned as sparse dataset features.
#' @param ... ignored by the print method.
#'
#' @details
#' The object contains `rows`, `columns`, zero-based `row_offsets` and
#' `column_indices`, and double-precision `values`.
#'
#' @returns
#' `dim()` returns the number of rows and columns as a numeric vector. `print()`
#' reports the dimensions and number of stored values and returns `x` invisibly.
#'
#' @seealso [fetch_data()]
#'
#' @name datamonger_csr_matrix
#' @rdname csr-matrix
#' @exportS3Method dim datamonger_csr_matrix
dim.datamonger_csr_matrix <- function(x) {
  c(x$rows, x$columns)
}

#' @rdname csr-matrix
#' @exportS3Method print datamonger_csr_matrix
print.datamonger_csr_matrix <- function(x, ...) {
  cat(
    "<datamonger_csr_matrix> ",
    x$rows,
    " x ",
    x$columns,
    " with ",
    length(x$values),
    " stored values\n",
    sep = ""
  )

  invisible(x)
}
