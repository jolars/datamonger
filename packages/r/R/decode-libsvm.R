.validate_libsvm_options <- function(options, decoder_version = 1L) {
  fields <- c(
    "index_base",
    "feature_count",
    "duplicate_features",
    "label_type",
    "row_order",
    "target_name"
  )
  sector <- "layout" %in% names(options)
  if (sector) {
    if (decoder_version != 3L || !identical(options$layout, "sector")) {
      .abort_category("unsupported-decoder", "layout must be sector with LIBSVM v3")
    }
    fields <- c(fields, "layout")
  }
  .require_exact_fields(options, fields, "LIBSVM options", "datamonger_unsupported_decoder")

  index_base <- if (sector) 0L else 1L
  if (
    !identical(options$index_base, index_base) ||
      !identical(options$duplicate_features, "error") ||
      !.is_scalar_character(options$label_type) ||
      !(options$label_type %in% c("int64", "float64")) ||
      !identical(options$row_order, "source") ||
      !.is_scalar_character(options$target_name) ||
      !nzchar(options$target_name) ||
      identical(options$target_name, "features") ||
      (sector && identical(options$target_name, "metadata")) ||
      !.is_exact_number(options$feature_count, minimum = 1)
  ) {
    .abort_category("unsupported-decoder", "unsupported LIBSVM recipe")
  }

  options
}

.sparse_data <- function(components) {
  features <- components[[1]]
  data <- structure(
    list(
      features = .native_sparse_matrix(
        features$rows,
        features$columns,
        features$row_offsets,
        features$column_indices,
        features$values
      ),
      response = .public_vector(components[[2]])
    ),
    class = "datamonger_sparse_dataset"
  )
  if (length(components) == 3L) {
    data$metadata <- .public_vector(components[[3]])
  }
  data
}

.decode_libsvm <- function(
  path,
  options,
  compression = "none",
  hash = FALSE,
  decoder_version = 1L
) {
  if (
    !(identical(decoder_version, 1L) ||
      identical(decoder_version, 2L) ||
      identical(decoder_version, 3L))
  ) {
    .abort_category("unsupported-decoder", "unsupported LIBSVM version")
  }
  options <- .validate_libsvm_options(options, decoder_version)
  decoder <- if (identical(options$layout, "sector")) {
    "sector"
  } else {
    c("libsvm", "libsvm-v2", "libsvm-v3")[[decoder_version]]
  }
  decoded <- .native_result(dm_decode(
    decoder,
    path,
    compression,
    options,
    hash
  ))
  decoded$data <- .sparse_data(decoded$components)
  decoded
}

.decode_libsvm_split <- function(
  train_path,
  test_path,
  options,
  train_compression = "none",
  test_compression = "none",
  hash = FALSE,
  decoder_version = 1L
) {
  if (
    !(identical(decoder_version, 1L) ||
      identical(decoder_version, 2L) ||
      identical(decoder_version, 3L))
  ) {
    .abort_category("unsupported-decoder", "unsupported LIBSVM version")
  }
  options <- .validate_libsvm_options(options, decoder_version)
  sector <- identical(options$layout, "sector")
  decoder <- if (sector) {
    "sector-split"
  } else {
    c("libsvm-split", "libsvm-split-v2", "libsvm-split-v3")[[decoder_version]]
  }
  decoded <- .native_result(dm_decode(
    decoder,
    c(train_path, test_path),
    c(train_compression, test_compression),
    options,
    hash
  ))
  width <- if (sector) 3L else 2L
  decoded$data <- structure(
    list(
      train = .sparse_data(decoded$components[seq_len(width)]),
      test = .sparse_data(decoded$components[width + seq_len(width)])
    ),
    class = "datamonger_sparse_dataset_split"
  )
  decoded
}

.validate_libsvm_multilabel_options <- function(options) {
  counts <- c("label_count", "label_index_base")
  scalar <- options[setdiff(names(options), counts)]
  if (
    "label_type" %in% names(scalar) ||
      !.is_exact_number(options$label_count, minimum = 1) ||
      !(identical(options$label_index_base, 0L) ||
        identical(options$label_index_base, 1L))
  ) {
    .abort_category("unsupported-decoder", "invalid multilabel LIBSVM options")
  }
  scalar$label_type <- "int64"
  .validate_libsvm_options(scalar)
  options
}

.decode_libsvm_multilabel <- function(path, options, compression, hash) {
  options <- .validate_libsvm_multilabel_options(options)
  decoded <- .native_result(dm_decode(
    "libsvm-multilabel",
    path,
    compression,
    options,
    hash
  ))
  matrices <- lapply(decoded$components, function(component) {
    .native_sparse_matrix(
      component$rows,
      component$columns,
      component$row_offsets,
      component$column_indices,
      component$values
    )
  })
  decoded$data <- structure(
    list(
      features = matrices[[1]],
      response = matrices[[2]],
      label_index_base = options$label_index_base
    ),
    class = "datamonger_multilabel_sparse_dataset"
  )
  decoded
}

.decode_svmlight_ranking <- function(path, options, compression, hash) {
  if (
    !(identical(options$index_base, 0L) || identical(options$index_base, 1L)) ||
      identical(options$target_name, "query_id")
  ) {
    .abort_category("unsupported-decoder", "invalid SVMLight ranking options")
  }
  scalar <- options
  scalar$index_base <- 1L
  .validate_libsvm_options(scalar)
  decoded <- .native_result(dm_decode(
    "svmlight-ranking",
    path,
    compression,
    options,
    hash
  ))
  data <- .sparse_data(decoded$components[1:2])
  data$query_id <- .public_vector(decoded$components[[3]])
  class(data) <- "datamonger_ranking_sparse_dataset"
  decoded$data <- data
  decoded
}
