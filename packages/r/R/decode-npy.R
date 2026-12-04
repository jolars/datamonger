.npy_setup <- function(dataset, representation) {
  fail <- function(message) .abort_category("unsupported-decoder", message)
  if (!identical(dataset$schema_version, 13L) ||
      !identical(dataset$modality, "array") ||
      !identical(representation$decoder_version, 1L)) {
    fail("NumPy version 1 requires a schema 13 array manifest")
  }
  encoded <- as.character(jsonlite::toJSON(
    representation$options, auto_unbox = TRUE, null = "null"
  ))
  roles <- .native_result(dm_npy_input_roles(encoded))
  artifacts <- .representation_artifacts(dataset, representation, roles)
  if (!all(vapply(artifacts, function(x) identical(x$format, "npy"), logical(1)))) {
    fail("NumPy inputs require NPY artifacts")
  }
  list(
    representation = representation,
    decoder = "npy",
    artifacts = artifacts,
    encoded = encoded,
    compressions = vapply(artifacts, .artifact_coding, character(1), schema = 13L)
  )
}

.decode_npy <- function(setup, paths, hash) {
  decoded <- .native_result(dm_decode(
    "npy", paths, setup$compressions, list(json = setup$encoded), hash
  ))
  data <- lapply(decoded$components, function(component) {
    dims <- switch(component$kind,
      dense_array = component$shape,
      dense_matrix = c(component$rows, component$columns)
    )
    values <- component$values
    if (!is.null(dims)) {
      if (any(dims > .Machine$integer.max)) {
        .abort_category("decode", "R cannot represent the NumPy array dimensions")
      }
      values <- aperm(array(values, rev(dims)), rev(seq_along(dims)))
    }
    if (identical(component$logical_type, "int64")) .new_int64(values) else values
  })
  names(data) <- vapply(decoded$components, `[[`, character(1), "name")
  decoded$data <- data
  decoded
}
