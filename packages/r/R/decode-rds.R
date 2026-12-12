rds_setup <- function(dataset, representation) {
  fail <- function(message) {
    abort_category("unsupported-decoder", message)
  }

  decoder <- representation$decoder

  if (
    dataset$schema_version < 13L ||
      !identical(dataset$modality, "tabular") ||
      !identical(representation$decoder_version, 1L)
  ) {
    fail(paste(decoder, "version 1 requires a compatible tabular manifest"))
  }

  artifacts <- representation_artifacts(dataset, representation, "data")
  artifact <- artifacts[[1]]

  if (!identical(artifact$format, decoder)) {
    fail(paste(decoder, "requires an artifact of the same format"))
  }

  options <- representation$options
  encoded <- as.character(jsonlite::toJSON(
    options,
    auto_unbox = TRUE,
    null = "null"
  ))
  validate <- if (identical(decoder, "rdata")) {
    dm_validate_rdata_v1
  } else {
    dm_validate_rds_v1
  }
  native_result(validate(encoded))
  list(
    representation = representation,
    decoder = decoder,
    artifacts = artifacts,
    options = options,
    encoded = encoded,
    compression = artifact_coding(artifact, dataset$schema_version),
    decode = decode_rds
  )
}

decode_rds <- function(setup, paths, hash) {
  decoded <- native_result(dm_decode(
    setup$decoder,
    paths[[1]],
    setup$compression,
    list(json = setup$encoded),
    hash
  ))
  data <- lapply(decoded$components, function(component) {
    if (identical(component$logical_type, "int64")) {
      values <- as.integer(component$values)
      values[!component$valid] <- NA_integer_
    } else {
      values <- public_vector(component)
    }

    if (identical(component$kind, "dense_matrix")) {
      values <- matrix(values, component$rows, component$columns, byrow = TRUE)
    }

    values
  })
  names(data) <- vapply(decoded$components, `[[`, character(1), "name")

  if (identical(setup$options$layout, "table")) {
    data <- structure(
      data,
      row.names = seq_along(data[[1]]),
      class = "data.frame"
    )
  }

  decoded$data <- data
  decoded
}
