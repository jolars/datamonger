delimited_setup <- function(dataset, representation) {
  fail <- function(message) {
    abort_category("unsupported-decoder", message)
  }

  version <- representation$decoder_version

  if (!is.integer(version) || length(version) != 1L || !(version %in% 1:4)) {
    fail("unsupported decoder or version")
  }

  minimum_schema <- c(1L, 5L, 10L, 13L)[[version]]

  if (dataset$schema_version < minimum_schema) {
    if (version == 2L) {
      fail("decoder version 2 requires manifest schema 5 or later")
    }

    fail(sprintf(
      "delimited-text version %d requires manifest schema %d",
      version,
      minimum_schema
    ))
  }

  if (version == 4L && !dm_supports_delimited_v4()) {
    fail("delimited-text version 4 requires an updated native decoder")
  }

  artifacts <- representation_artifacts(dataset, representation, "data")
  artifact <- artifacts[[1]]
  options <- require_object(representation$options, "representation options")
  compression <- artifact_coding(artifact, dataset$schema_version)
  format <- require_string(artifact$format, "artifact format")

  if (version == 4L && !identical(format, "tsv")) {
    fail("delimited-text version 4 requires a TSV artifact")
  }

  delimiters <- switch(
    format,
    csv = if (version >= 2L) c(",", ";") else ",",
    tsv = "\t"
  )

  if (is.null(delimiters)) {
    fail("delimited-text requires CSV or TSV")
  }

  if (
    !is_scalar_character(options$delimiter) ||
      !(options$delimiter %in% delimiters)
  ) {
    fail("artifact format and delimiter disagree")
  }

  list(
    representation = representation,
    artifacts = artifacts,
    options = options,
    compression = compression,
    decode = function(setup, paths, hash) {
      decode_delimited(
        paths[[1]],
        setup$options,
        setup$compression,
        hash,
        setup$representation$decoder_version
      )
    }
  )
}

validate_delimited_options <- function(options, decoder_version = 1L) {
  if (
    !is.integer(decoder_version) ||
      length(decoder_version) != 1L ||
      !(decoder_version %in% 1:4)
  ) {
    abort_category("unsupported-decoder", "unsupported delimited-text version")
  }

  require_object(options, "decoder options", "datamonger_unsupported_decoder")
  required <- c(
    "encoding",
    "delimiter",
    "header",
    "quote",
    "escape",
    "row_order",
    "columns"
  )
  supported <- c(required, "missing_values")

  if (decoder_version >= 3L) {
    supported <- c(supported, "skip_lines")
  }

  unknown <- setdiff(names(options), supported)
  missing <- setdiff(required, names(options))

  if (length(unknown)) {
    abort_category(
      "unsupported-decoder",
      paste0("unsupported decoder options: ", paste(unknown, collapse = ", "))
    )
  }

  if (length(missing)) {
    abort_category(
      "unsupported-decoder",
      paste0("missing decoder options: ", paste(missing, collapse = ", "))
    )
  }

  expected <- list(
    encoding = "utf-8",
    quote = if (decoder_version == 4L) NULL else "\"",
    escape = if (decoder_version == 4L) "none" else "double",
    row_order = "source"
  )

  for (name in names(expected)) {
    if (!identical(options[[name]], expected[[name]])) {
      abort_category(
        "unsupported-decoder",
        paste0("unsupported ", name, " option")
      )
    }
  }

  if (
    !is_scalar_logical(options$header) ||
      (decoder_version < 3L && !options$header)
  ) {
    abort_category("unsupported-decoder", "unsupported header option")
  }

  skip_lines <- if ("skip_lines" %in% names(options)) options$skip_lines else 0L

  if (!is_exact_number(skip_lines) || skip_lines > 2^32 - 1) {
    abort_category(
      "unsupported-decoder",
      "skip_lines must be an unsigned 32-bit integer"
    )
  }

  delimiters <- if (decoder_version == 4L) "\t" else c(",", ";", "\t")

  if (
    !is_scalar_character(options$delimiter) ||
      !(options$delimiter %in% delimiters)
  ) {
    abort_category("unsupported-decoder", "unsupported delimiter")
  }

  missing_values <- options$missing_values %||% list()
  require_array(
    missing_values,
    "missing_values",
    "datamonger_unsupported_decoder"
  )

  if (
    !all(vapply(missing_values, is_scalar_character, logical(1))) ||
      anyDuplicated(unlist(missing_values, use.names = FALSE))
  ) {
    abort_category(
      "unsupported-decoder",
      "missing values must be unique strings"
    )
  }

  columns <- require_array(
    options$columns,
    "columns",
    "datamonger_unsupported_decoder"
  )
  parsed <- lapply(columns, function(column) {
    require_exact_fields(
      column,
      c("name", "type"),
      "column",
      "datamonger_unsupported_decoder"
    )

    if (
      !is_scalar_character(column$name) ||
        !nzchar(column$name) ||
        !is_scalar_character(column$type) ||
        !(column$type %in% c("float64", "int64", "string", "bool"))
    ) {
      abort_category("unsupported-decoder", "column name or type is invalid")
    }

    column
  })
  names <- vapply(parsed, `[[`, character(1), "name")

  if (!length(parsed) || anyDuplicated(names)) {
    abort_category(
      "unsupported-decoder",
      "column names must be nonempty and unique"
    )
  }

  list(
    columns = parsed,
    missing_values = unlist(missing_values, use.names = FALSE),
    delimiter = options$delimiter,
    header = options$header,
    skip_lines = skip_lines
  )
}

decode_delimited <- function(
  path,
  options,
  compression = "none",
  hash = FALSE,
  decoder_version = 1L
) {
  decoded <- decode_delimited_components(
    path,
    options,
    compression,
    hash,
    decoder_version
  )
  decoded$data <- delimited_frame(decoded$components)
  decoded
}

decode_delimited_components <- function(
  path,
  options,
  compression,
  hash,
  decoder_version
) {
  options <- validate_delimited_options(options, decoder_version)
  decoder <- if (decoder_version == 4L) {
    if (!dm_supports_delimited_v4()) {
      abort_category(
        "unsupported-decoder",
        "delimited-text version 4 requires an updated native decoder"
      )
    }

    "delimited-text-v4"
  } else if (decoder_version == 3L) {
    "delimited-text-v3"
  } else {
    "delimited-text"
  }

  native_result(dm_decode(decoder, path, compression, options, hash))
}

delimited_frame <- function(components) {
  columns <- lapply(components, public_vector)
  names(columns) <- vapply(components, `[[`, character(1), "name")
  structure(columns, row.names = seq_along(columns[[1]]), class = "data.frame")
}
