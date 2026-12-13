libsvm_setup <- function(dataset, representation) {
  fail <- function(message) {
    abort_category("unsupported-decoder", message)
  }

  decoder <- representation$decoder
  version <- representation$decoder_version
  schema <- dataset$schema_version
  supported_versions <- if (decoder %in% c("libsvm", "libsvm-split")) {
    1:3
  } else {
    1L
  }

  if (
    !is.integer(version) ||
      length(version) != 1L ||
      !(version %in% supported_versions)
  ) {
    fail("unsupported decoder or version")
  }

  if (version == 2L) {
    if (schema < 5L) {
      fail("decoder version 2 requires manifest schema 5 or later")
    }

    if (!dm_supports_libsvm_v2()) {
      fail("LIBSVM v2 requires the updated native core")
    }
  }

  if (version == 3L) {
    if (schema < 13L) {
      fail("LIBSVM v3 requires manifest schema 13")
    }

    if (!dm_supports_libsvm_v3()) {
      fail("LIBSVM v3 requires the updated native core")
    }
  }

  if (decoder == "svmlight-ranking") {
    if (schema < 7L) {
      fail("SVMLight ranking requires manifest schema 7 and decoder version 1")
    }

    if (!dm_supports_svmlight_ranking()) {
      fail("SVMLight ranking requires an updated native core")
    }
  }

  if (decoder == "libsvm-multilabel") {
    if (schema < 6L) {
      fail("multilabel LIBSVM version 1 requires manifest schema 6")
    }

    if (!dm_supports_libsvm_multilabel()) {
      fail("multilabel LIBSVM requires an updated native core")
    }
  }

  roles <- if (decoder == "libsvm-split") c("train", "test") else "data"
  artifacts <- representation_artifacts(dataset, representation, roles)
  options <- require_object(representation$options, "representation options")
  compressions <- vapply(
    artifacts,
    artifact_coding,
    character(1),
    schema = schema
  )
  formats <- vapply(
    artifacts,
    function(artifact) require_string(artifact$format, "artifact format"),
    character(1)
  )

  if (!all(formats %in% c("libsvm", "svmlight"))) {
    fail("LIBSVM decoder requires LIBSVM or SVMLight")
  }

  decode <- switch(
    decoder,
    libsvm = function(setup, paths, hash) {
      decode_libsvm(
        paths[[1]],
        setup$options,
        setup$compressions[[1]],
        hash,
        setup$representation$decoder_version
      )
    },
    `libsvm-split` = function(setup, paths, hash) {
      decode_libsvm_split(
        paths[[1]],
        paths[[2]],
        setup$options,
        setup$compressions[[1]],
        setup$compressions[[2]],
        hash,
        setup$representation$decoder_version
      )
    },
    `libsvm-multilabel` = function(setup, paths, hash) {
      decode_libsvm_multilabel(
        paths[[1]],
        setup$options,
        setup$compressions[[1]],
        hash
      )
    },
    `svmlight-ranking` = function(setup, paths, hash) {
      decode_svmlight_ranking(
        paths[[1]],
        setup$options,
        setup$compressions[[1]],
        hash
      )
    }
  )

  list(
    representation = representation,
    artifacts = artifacts,
    options = options,
    compressions = compressions,
    decode = decode
  )
}

validate_libsvm_options <- function(options, decoder_version = 1L) {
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
      abort_category(
        "unsupported-decoder",
        "layout must be sector with LIBSVM v3"
      )
    }

    fields <- c(fields, "layout")
  }

  require_exact_fields(
    options,
    fields,
    "LIBSVM options",
    "datamonger_unsupported_decoder"
  )

  index_base <- if (sector) 0L else 1L

  if (
    !identical(options$index_base, index_base) ||
      !identical(options$duplicate_features, "error") ||
      !is_scalar_character(options$label_type) ||
      !(options$label_type %in% c("int64", "float64")) ||
      !identical(options$row_order, "source") ||
      !is_scalar_character(options$target_name) ||
      !nzchar(options$target_name) ||
      identical(options$target_name, "features") ||
      (sector && identical(options$target_name, "metadata")) ||
      !is_exact_number(options$feature_count, minimum = 1)
  ) {
    abort_category("unsupported-decoder", "unsupported LIBSVM recipe")
  }

  options
}

sparse_data <- function(components) {
  features <- components[[1]]
  data <- structure(
    list(
      features = native_sparse_matrix(
        features$rows,
        features$columns,
        features$row_offsets,
        features$column_indices,
        features$values
      ),
      response = public_vector(components[[2]])
    ),
    class = "datamonger_sparse_dataset"
  )

  if (length(components) == 3L) {
    data$metadata <- public_vector(components[[3]])
  }

  data
}

decode_libsvm <- function(
  path,
  options,
  compression = "none",
  hash = FALSE,
  decoder_version = 1L
) {
  decoded <- decode_libsvm_components(
    path, options, compression, hash, decoder_version
  )
  decoded$data <- sparse_data(decoded$components)
  decoded
}

decode_libsvm_components <- function(
  path,
  options,
  compression,
  hash,
  decoder_version
) {
  if (
    !(identical(decoder_version, 1L) ||
      identical(decoder_version, 2L) ||
      identical(decoder_version, 3L))
  ) {
    abort_category("unsupported-decoder", "unsupported LIBSVM version")
  }

  options <- validate_libsvm_options(options, decoder_version)
  decoder <- if (identical(options$layout, "sector")) {
    "sector"
  } else {
    c("libsvm", "libsvm-v2", "libsvm-v3")[[decoder_version]]
  }
  native_result(dm_decode(decoder, path, compression, options, hash))
}

decode_libsvm_split <- function(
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
    abort_category("unsupported-decoder", "unsupported LIBSVM version")
  }

  options <- validate_libsvm_options(options, decoder_version)
  sector <- identical(options$layout, "sector")
  decoder <- if (sector) {
    "sector-split"
  } else {
    c("libsvm-split", "libsvm-split-v2", "libsvm-split-v3")[[decoder_version]]
  }
  decoded <- native_result(dm_decode(
    decoder,
    c(train_path, test_path),
    c(train_compression, test_compression),
    options,
    hash
  ))
  width <- if (sector) 3L else 2L
  decoded$data <- structure(
    list(
      train = sparse_data(decoded$components[seq_len(width)]),
      test = sparse_data(decoded$components[width + seq_len(width)])
    ),
    class = "datamonger_sparse_dataset_split"
  )

  decoded
}

validate_libsvm_multilabel_options <- function(options) {
  counts <- c("label_count", "label_index_base")
  scalar <- options[setdiff(names(options), counts)]

  if (
    "label_type" %in% names(scalar) ||
      !is_exact_number(options$label_count, minimum = 1) ||
      !(identical(options$label_index_base, 0L) ||
        identical(options$label_index_base, 1L))
  ) {
    abort_category("unsupported-decoder", "invalid multilabel LIBSVM options")
  }

  scalar$label_type <- "int64"
  validate_libsvm_options(scalar)
  options
}

decode_libsvm_multilabel <- function(path, options, compression, hash) {
  options <- validate_libsvm_multilabel_options(options)
  decoded <- native_result(dm_decode(
    "libsvm-multilabel",
    path,
    compression,
    options,
    hash
  ))
  matrices <- lapply(decoded$components, function(component) {
    native_sparse_matrix(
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

decode_svmlight_ranking <- function(path, options, compression, hash) {
  if (
    !(identical(options$index_base, 0L) || identical(options$index_base, 1L)) ||
      identical(options$target_name, "query_id")
  ) {
    abort_category("unsupported-decoder", "invalid SVMLight ranking options")
  }

  scalar <- options
  scalar$index_base <- 1L
  validate_libsvm_options(scalar)
  decoded <- native_result(dm_decode(
    "svmlight-ranking",
    path,
    compression,
    options,
    hash
  ))
  data <- sparse_data(decoded$components[1:2])
  data$query_id <- public_vector(decoded$components[[3]])
  class(data) <- "datamonger_ranking_sparse_dataset"
  decoded$data <- data
  decoded
}
