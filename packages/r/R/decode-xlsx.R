.xlsx_setup <- function(dataset, representation) {
  fail <- function(message) .abort_category("unsupported-decoder", message)
  if (!identical(dataset$schema_version, 13L) ||
      !identical(dataset$modality, "tabular") ||
      !identical(representation$decoder_version, 1L)) {
    fail("XLSX version 1 requires a schema 13 tabular manifest")
  }
  artifacts <- .representation_artifacts(dataset, representation, "data")
  artifact <- artifacts[[1]]
  if (!identical(artifact$format, "xlsx") ||
      !identical(.artifact_coding(artifact, 13L), "none")) {
    fail("XLSX requires a direct workbook artifact")
  }

  encoded <- as.character(jsonlite::toJSON(
    representation$options, auto_unbox = TRUE, null = "null"
  ))
  .native_result(dm_validate_xlsx_v1(encoded))
  list(
    representation = representation,
    decoder = "xlsx",
    artifacts = artifacts,
    encoded = encoded
  )
}

.decode_xlsx <- function(setup, path, hash) {
  decoded <- .native_result(dm_decode(
    "xlsx", path, "none", list(json = setup$encoded), hash
  ))
  decoded$data <- .delimited_frame(decoded$components)
  decoded
}
