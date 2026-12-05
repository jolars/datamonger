.file_table_setup <- function(dataset, representation) {
  fail <- function(message) .abort_category("unsupported-decoder", message)
  decoder <- representation$decoder
  label <- switch(decoder, xlsx = "XLSX", parquet = "Parquet", `geo-table` = "GEO table")
  if (!identical(dataset$schema_version, 13L) ||
      !identical(dataset$modality, "tabular") ||
      !identical(representation$decoder_version, 1L)) {
    fail(paste(label, "version 1 requires a schema 13 tabular manifest"))
  }
  artifacts <- .representation_artifacts(dataset, representation, "data")
  artifact <- artifacts[[1]]
  compression <- .artifact_coding(artifact, 13L)
  if (identical(decoder, "geo-table")) {
    if (!identical(artifact$format, decoder) || !(compression %in% c("none", "gzip"))) {
      fail("GEO table requires a plain or gzip GEO table artifact")
    }
  } else if (!identical(artifact$format, decoder) || !identical(compression, "none")) {
    kind <- if (identical(decoder, "xlsx")) "workbook" else "Parquet"
    fail(paste(label, "requires a direct", kind, "artifact"))
  }

  encoded <- as.character(jsonlite::toJSON(
    representation$options, auto_unbox = TRUE, null = "null"
  ))
  .native_result(switch(
    decoder,
    xlsx = dm_validate_xlsx_v1(encoded),
    parquet = dm_validate_parquet_v1(encoded),
    `geo-table` = dm_validate_geo_table_v1(encoded)
  ))
  list(
    representation = representation,
    decoder = decoder,
    artifacts = artifacts,
    compression = compression,
    encoded = encoded
  )
}

.decode_file_table <- function(setup, path, hash) {
  decoded <- .native_result(dm_decode(
    setup$decoder, path, setup$compression, list(json = setup$encoded), hash
  ))
  decoded$data <- .delimited_frame(decoded$components)
  decoded
}
