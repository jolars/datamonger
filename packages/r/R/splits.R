split_component_name <- function(split, component) {
  escape <- function(value) {
    gsub("/", "~1", gsub("~", "~0", value, fixed = TRUE), fixed = TRUE)
  }

  paste0(escape(split), "/", escape(component))
}

named_splits_setup <- function(dataset, representation) {
  if (identical(representation$decoder_version, 2L)) {
    recipe <- row_split_recipe(representation, dataset$schema_version)
    child <- dataset
    child$representation <- recipe$table
    table <- prepare_representation(child)
    validate_delimited_options(table$options, recipe$table$decoder_version)
    return(list(
      representation = representation,
      ranges = recipe$ranges,
      table = table,
      artifacts = table$artifacts,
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

  if (schema_version < 12L) {
    fail("named-splits version 2 requires manifest schema 12")
  }

  options <- representation$options

  if (!is.list(options) || !setequal(names(options), c("table", "splits"))) {
    fail("named-splits version 2 requires table and splits options")
  }

  table <- options$table

  if (
    !is.list(table) ||
      !setequal(names(table), c("decoder", "decoder_version", "options")) ||
      !identical(table$decoder, "delimited-text")
  ) {
    fail("named-splits version 2 requires a delimited-text table recipe")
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

  table$inputs <- representation$inputs
  list(table = table, ranges = ranges)
}

decode_row_splits <- function(setup, paths, hash) {
  table <- setup$table
  columns <- decode_delimited_components(
    paths[[1]],
    table$options,
    table$compression,
    FALSE,
    table$representation$decoder_version
  )$components
  row_count <- length(columns[[1]]$valid)

  for (split in setup$ranges) {
    if (split$stop > row_count) {
      abort_category(
        "decode",
        paste("row range exceeds table for split", split$name)
      )
    }
  }

  data <- list()
  components <- list()

  for (split in setup$ranges) {
    rows <- split$start + seq_len(split$stop - split$start)
    selected <- lapply(columns, function(column) {
      column$values <- column$values[rows]
      column$valid <- column$valid[rows]
      column
    })
    data[[split$name]] <- delimited_frame(selected)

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
