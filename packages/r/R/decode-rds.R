.rds_setup <- function(dataset, representation) {
  fail <- function(message) .abort_category("unsupported-decoder", message)
  if (!identical(dataset$schema_version, 13L) ||
      !identical(dataset$modality, "tabular") ||
      !identical(representation$decoder_version, 1L)) {
    fail("RDS version 1 requires a schema 13 tabular manifest")
  }
  artifacts <- .representation_artifacts(dataset, representation, "data")
  artifact <- artifacts[[1]]
  if (!identical(artifact$format, "rds")) {
    fail("RDS requires an rds artifact")
  }

  options <- representation$options
  encoded <- as.character(jsonlite::toJSON(options, auto_unbox = TRUE, null = "null"))
  .native_result(dm_validate_rds_v1(encoded))
  list(
    representation = representation,
    decoder = "rds",
    artifacts = artifacts,
    options = options,
    encoded = encoded,
    compression = .artifact_coding(artifact, dataset$schema_version)
  )
}

.decode_rds <- function(setup, path, hash) {
  decoded <- .native_result(dm_decode(
    "rds", path, setup$compression, list(json = setup$encoded), hash
  ))
  data <- lapply(decoded$components, function(component) {
    if (identical(component$logical_type, "int64")) {
      values <- as.integer(component$values)
      values[!component$valid] <- NA_integer_
    } else {
      values <- .public_vector(component)
    }
    if (identical(component$kind, "dense_matrix")) {
      values <- matrix(values, component$rows, component$columns, byrow = TRUE)
    }
    values
  })
  names(data) <- vapply(decoded$components, `[[`, character(1), "name")
  if (identical(setup$options$layout, "table")) {
    data <- structure(data, row.names = seq_along(data[[1]]), class = "data.frame")
  }
  decoded$data <- data
  decoded
}
