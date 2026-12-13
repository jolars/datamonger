split_component_name <- function(split, component) {
  escape <- function(value) {
    gsub("/", "~1", gsub("~", "~0", value, fixed = TRUE), fixed = TRUE)
  }

  paste0(escape(split), "/", escape(component))
}

named_splits_setup <- function(dataset, representation) {
  if (
    identical(representation$decoder_version, 2L) ||
      identical(representation$decoder_version, 3L)
  ) {
    recipe <- row_split_recipe(representation, dataset$schema_version)
    child <- dataset
    child$representation <- recipe$source
    source <- prepare_representation(child)
    version <- recipe$source$decoder_version
    if (identical(recipe$source$decoder, "libsvm")) {
      validate_libsvm_options(source$options, version)
    } else {
      validate_delimited_options(source$options, version)
    }
    return(list(
      representation = representation,
      ranges = recipe$ranges,
      source = source,
      artifacts = source$artifacts,
      decode = decode_row_splits
    ))
  }

  if (dataset$schema_version < 4L) {
    abort_category(
      "unsupported-decoder",
      "named-splits requires manifest schema 4"
    )
  }

  recipes <- split_recipes(representation)
  children <- lapply(recipes, function(recipe) {
    child <- dataset
    child$representation <- list(
      decoder = recipe$decoder,
      decoder_version = recipe$decoder_version,
      inputs = list(data = representation$inputs[[recipe$name]]),
      options = recipe$options
    )

    prepare_representation(child)
  })
  names(children) <- vapply(recipes, `[[`, character(1), "name")
  list(
    representation = representation,
    children = children,
    artifacts = unlist(
      lapply(children, `[[`, "artifacts"),
      recursive = FALSE,
      use.names = FALSE
    ),
    decode = decode_named_splits
  )
}

split_recipes <- function(representation) {
  fail <- function(message) {
    abort_category("unsupported-decoder", message)
  }

  if (!identical(representation$decoder_version, 1L)) {
    fail("unsupported named-splits version")
  }

  options <- representation$options

  if (!is.list(options) || !setequal(names(options), "splits")) {
    fail("named-splits options must contain exactly splits")
  }

  splits <- options$splits

  if (!is.list(splits) || length(splits) == 0L || !is.null(names(splits))) {
    fail("splits must be a nonempty array")
  }

  split_names <- character()

  for (split in splits) {
    fields <- c("name", "decoder", "decoder_version", "options")

    if (!is.list(split) || !setequal(names(split), fields)) {
      fail("invalid split recipe fields")
    }

    if (
      !is_scalar_character(split$name) ||
        !nzchar(split$name) ||
        split$name %in% split_names
    ) {
      fail("split names must be nonempty and unique")
    }

    split_names <- c(split_names, split$name)

    versions <- if (identical(split$decoder, "delimited-text")) 1:4 else 1:3

    if (
      !is.integer(split$decoder_version) ||
        length(split$decoder_version) != 1L ||
        !(split$decoder_version %in% versions) ||
        !is_scalar_character(split$decoder) ||
        !(split$decoder %in%
          c(
            "delimited-text",
            "libsvm",
            "libsvm-multilabel",
            "svmlight-ranking"
          )) ||
        !is.list(split$options)
    ) {
      fail("unsupported split decoder recipe")
    }
  }

  if (
    !is.list(representation$inputs) ||
      !setequal(names(representation$inputs), split_names)
  ) {
    fail("input names must match the declared split names")
  }

  splits
}

decode_named_splits <- function(setup, paths, hash) {
  data <- list()
  components <- list()

  for (i in seq_along(setup$children)) {
    child <- setup$children[[i]]
    decoded <- child$decode(child, paths[i], FALSE)
    name <- names(setup$children)[[i]]
    data[[name]] <- decoded$data

    for (component in decoded$components) {
      component$name <- split_component_name(name, component$name)
      components[[length(components) + 1L]] <- component
    }
  }

  list(
    data = structure(data, class = c("datamonger_dataset_splits", "list")),
    components = components,
    canonical_digest = if (hash) canonical_sha256(components) else NULL
  )
}

row_split_recipe <- function(representation, schema_version) {
  fail <- function(message) {
    abort_category("unsupported-decoder", message)
  }

  version <- representation$decoder_version
  if (identical(version, 2L) && schema_version >= 12L) {
    role <- "table"
    decoder <- "delimited-text"
  } else if (identical(version, 3L) && identical(schema_version, 15L)) {
    role <- "sparse"
    decoder <- "libsvm"
  } else {
    fail("unsupported named-splits version for this manifest schema")
  }

  options <- representation$options

  if (!is.list(options) || !setequal(names(options), c(role, "splits"))) {
    fail(paste("named-splits requires", role, "and splits options"))
  }

  source <- options[[role]]

  if (
    !is.list(source) ||
      !setequal(names(source), c("decoder", "decoder_version", "options")) ||
      !identical(source$decoder, decoder)
  ) {
    fail(paste("named-splits requires a", decoder, "recipe"))
  }

  ranges <- options$splits

  if (!is.list(ranges) || !length(ranges) || !is.null(names(ranges))) {
    fail("splits must be a nonempty array")
  }

  split_names <- character()

  for (split in ranges) {
    if (
      !is.list(split) || !setequal(names(split), c("name", "start", "stop"))
    ) {
      fail("invalid row range fields")
    }

    if (
      !is_scalar_character(split$name) ||
        !nzchar(split$name) ||
        split$name %in% split_names
    ) {
      fail("split names must be nonempty and unique")
    }

    if (
      !is_exact_number(split$start) ||
        !is_exact_number(split$stop) ||
        split$start > split$stop
    ) {
      fail(paste("invalid row range for split", split$name))
    }

    split_names <- c(split_names, split$name)
  }

  source$inputs <- representation$inputs
  list(source = source, ranges = ranges)
}

slice_split_rows <- function(component, start, stop) {
  rows <- start + seq_len(stop - start)
  if (identical(component$kind, "sparse_matrix")) {
    offsets <- component$row_offsets[(start + 1):(stop + 1)]
    first <- offsets[[1]]
    entries <- first + seq_len(offsets[[length(offsets)]] - first)
    component$rows <- stop - start
    component$row_offsets <- offsets - first
    component$column_indices <- component$column_indices[entries]
    component$values <- component$values[entries]
  } else {
    component$values <- component$values[rows]
    component$valid <- component$valid[rows]
  }
  component
}

decode_row_splits <- function(setup, paths, hash) {
  source <- setup$source
  version <- source$representation$decoder_version
  sparse <- identical(source$representation$decoder, "libsvm")
  if (sparse) {
    columns <- decode_libsvm_components(
      paths[[1]], source$options, source$compressions[[1]], FALSE, version
    )$components
    row_count <- columns[[1]]$rows
  } else {
    columns <- decode_delimited_components(
      paths[[1]], source$options, source$compression, FALSE, version
    )$components
    row_count <- length(columns[[1]]$valid)
  }

  for (split in setup$ranges) {
    if (split$stop > row_count) {
      abort_category(
        "decode",
        paste("row range exceeds source for split", split$name)
      )
    }
  }

  data <- list()
  components <- list()

  for (split in setup$ranges) {
    selected <- lapply(columns, slice_split_rows, split$start, split$stop)
    data[[split$name]] <- if (sparse) sparse_data(selected) else delimited_frame(selected)

    for (component in selected) {
      component$name <- split_component_name(split$name, component$name)
      components[[length(components) + 1L]] <- component
    }
  }

  list(
    data = structure(data, class = c("datamonger_dataset_splits", "list")),
    components = components,
    canonical_digest = if (hash) canonical_sha256(components) else NULL
  )
}
