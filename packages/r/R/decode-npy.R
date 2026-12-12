array_setup <- function(dataset, representation) {
  fail <- function(message) {
    abort_category("unsupported-decoder", message)
  }

  decoder <- representation$decoder
  label <- if (identical(decoder, "npy")) "NumPy" else "HDF5"

  if (
    dataset$schema_version < 13L ||
      !identical(dataset$modality, "array") ||
      !identical(representation$decoder_version, 1L)
  ) {
    fail(paste(label, "version 1 requires a schema 13 array manifest"))
  }

  encoded <- as.character(jsonlite::toJSON(
    representation$options,
    auto_unbox = TRUE,
    null = "null"
  ))

  if (identical(decoder, "hdf5")) {
    native_result(dm_validate_hdf5_v1(encoded))
    roles <- "data"
  } else {
    roles <- native_result(dm_npy_input_roles(encoded))
  }

  artifacts <- representation_artifacts(dataset, representation, roles)
  compressions <- vapply(
    artifacts,
    artifact_coding,
    character(1),
    schema = dataset$schema_version
  )

  if (identical(decoder, "hdf5")) {
    if (
      !identical(artifacts[[1L]]$format, "hdf5") || compressions[[1L]] != "none"
    ) {
      fail("HDF5 requires a direct HDF5 artifact")
    }
  } else if (
    !all(vapply(artifacts, function(x) identical(x$format, "npy"), logical(1)))
  ) {
    fail("NumPy inputs require NPY artifacts")
  }

  list(
    representation = representation,
    decoder = decoder,
    artifacts = artifacts,
    encoded = encoded,
    compressions = compressions,
    decode = decode_arrays
  )
}

decode_arrays <- function(setup, paths, hash) {
  decoded <- native_result(dm_decode(
    setup$decoder,
    paths,
    setup$compressions,
    list(json = setup$encoded),
    hash
  ))
  data <- lapply(decoded$components, function(component) {
    dims <- switch(
      component$kind,
      dense_array = component$shape,
      dense_matrix = c(component$rows, component$columns)
    )
    values <- component$values

    if (!is.null(dims)) {
      if (any(dims > .Machine$integer.max)) {
        abort_category(
          "decode",
          "R cannot represent the decoded array dimensions"
        )
      }

      values <- aperm(array(values, rev(dims)), rev(seq_along(dims)))
    }

    if (identical(component$logical_type, "int64")) {
      new_int64(values)
    } else {
      values
    }
  })
  names(data) <- vapply(decoded$components, `[[`, character(1), "name")
  decoded$data <- data
  decoded
}
