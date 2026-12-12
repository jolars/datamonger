dense_text_setup <- function(dataset, representation) {
  fail <- function(message) {
    abort_category("unsupported-decoder", message)
  }

  if (
    dataset$schema_version < 15L ||
      !identical(dataset$modality, "tabular") ||
      !identical(representation$decoder_version, 1L)
  ) {
    fail("dense text splits require manifest schema 15 and decoder version 1")
  }

  if (!dm_supports_dense_text_splits()) {
    fail("dense text splits require an updated native core")
  }

  options <- representation$options

  if (
    !is.list(options) ||
      !setequal(names(options), c("feature_count", "splits")) ||
      !is_exact_number(options$feature_count, minimum = 1)
  ) {
    fail("invalid dense text splits options")
  }

  splits <- options$splits

  if (!is.list(splits) || !length(splits) || !is.null(names(splits))) {
    fail("dense text splits require ordered splits")
  }

  roles <- character()
  split_names <- character()

  for (split in splits) {
    if (
      !is.list(split) ||
        !setequal(names(split), c("name", "labeled")) ||
        !is_scalar_character(split$name) ||
        !nzchar(split$name) ||
        split$name %in% split_names ||
        !is.logical(split$labeled) ||
        length(split$labeled) != 1L ||
        is.na(split$labeled)
    ) {
      fail("invalid dense text split")
    }

    split_names <- c(split_names, split$name)
    roles <- c(roles, split_component_name(split$name, "features"))

    if (split$labeled) {
      roles <- c(roles, split_component_name(split$name, "response"))
    }
  }

  artifacts <- representation_artifacts(dataset, representation, roles)

  if (
    !all(vapply(
      artifacts,
      function(artifact) identical(artifact$format, "whitespace-integers"),
      logical(1)
    ))
  ) {
    fail("dense text inputs require whitespace-integers artifacts")
  }
  # Keep the exact integer width when jsonlite would format a double in scientific notation.
  encoded <- sprintf(
    '{"feature_count":%.0f,"splits":%s}',
    options$feature_count,
    jsonlite::toJSON(splits, auto_unbox = TRUE)
  )

  list(
    representation = representation,
    decoder = "dense-text-splits",
    artifacts = artifacts,
    compressions = vapply(
      artifacts,
      artifact_coding,
      character(1),
      schema = dataset$schema_version
    ),
    encoded = encoded,
    splits = splits,
    decode = decode_dense_text_splits
  )
}

decode_dense_text_splits <- function(setup, paths, hash) {
  decoded <- decode_arrays(setup, paths, hash)
  data <- list()

  for (split in setup$splits) {
    name <- split$name
    data[[name]] <- list(
      features = decoded$data[[split_component_name(name, "features")]],
      response = decoded$data[[split_component_name(name, "response")]]
    )
  }

  decoded$data <- structure(
    data,
    class = c("datamonger_dataset_splits", "list")
  )
  decoded
}
