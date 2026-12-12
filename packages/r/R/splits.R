.split_component_name <- function(split, component) {
  escape <- function(value) {
    gsub("/", "~1", gsub("~", "~0", value, fixed = TRUE), fixed = TRUE)
  }
  paste0(escape(split), "/", escape(component))
}

.split_recipes <- function(representation) {
  fail <- function(message) {
    .abort_category("unsupported-decoder", message)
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
      !.is_scalar_character(split$name) ||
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
        !.is_scalar_character(split$decoder) ||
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

.decode_setup <- function(setup, paths, hash) {
  if (setup$decoder %in% c("npy", "hdf5")) {
    return(.decode_arrays(setup, paths, hash))
  }
  if (identical(setup$decoder, "named-splits")) {
    if (!is.null(setup$ranges)) {
      return(.decode_row_splits(setup, paths[[1]], hash))
    }
    data <- list()
    components <- list()
    for (i in seq_along(setup$children)) {
      child <- .decode_setup(setup$children[[i]], paths[i], FALSE)
      name <- setup$options$splits[[i]]$name
      data[[name]] <- child$data
      for (component in child$components) {
        component$name <- .split_component_name(name, component$name)
        components[[length(components) + 1L]] <- component
      }
    }
    return(list(
      data = structure(data, class = c("datamonger_dataset_splits", "list")),
      components = components,
      canonical_digest = if (hash) .canonical_sha256(components) else NULL
    ))
  }

  if (identical(setup$decoder, "dense-text-splits")) {
    return(.decode_dense_text_splits(setup, paths, hash))
  }

  if (identical(setup$decoder, "sparse-label-join")) {
    return(.decode_sparse_labels(setup, paths, hash))
  }

  if (setup$decoder %in% c("graph-tables", "hif", "ahorn")) {
    return(.decode_graph(setup, paths, hash))
  }

  switch(
    setup$decoder,
    `sparse-arff` = ,
    `geo-table` = ,
    parquet = ,
    xlsx = .decode_file_table(setup, paths[[1]], hash),
    rdata = ,
    rds = .decode_rds(setup, paths[[1]], hash),
    `delimited-text` = .decode_delimited(
      paths[[1]],
      setup$options,
      setup$compressions[[1]],
      hash = hash,
      decoder_version = setup$representation$decoder_version
    ),
    `svmlight-ranking` = .decode_svmlight_ranking(
      paths[[1]],
      setup$options,
      setup$compressions[[1]],
      hash
    ),
    `libsvm-multilabel` = .decode_libsvm_multilabel(
      paths[[1]],
      setup$options,
      setup$compressions[[1]],
      hash
    ),
    libsvm = .decode_libsvm(
      paths[[1]],
      setup$options,
      setup$compressions[[1]],
      hash = hash,
      decoder_version = setup$representation$decoder_version
    ),
    `libsvm-split` = .decode_libsvm_split(
      paths[[1]],
      paths[[2]],
      setup$options,
      setup$compressions[[1]],
      setup$compressions[[2]],
      hash = hash,
      decoder_version = setup$representation$decoder_version
    )
  )
}


.row_split_recipe <- function(representation, schema_version) {
  fail <- function(message) .abort_category("unsupported-decoder", message)
  if (!(schema_version %in% 12:15)) {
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
    if (!is.list(split) || !setequal(names(split), c("name", "start", "stop"))) {
      fail("invalid row range fields")
    }
    if (
      !.is_scalar_character(split$name) ||
        !nzchar(split$name) ||
        split$name %in% split_names
    ) {
      fail("split names must be nonempty and unique")
    }
    if (
      !.is_exact_number(split$start) ||
        !.is_exact_number(split$stop) ||
        split$start > split$stop
    ) {
      fail(paste("invalid row range for split", split$name))
    }
    split_names <- c(split_names, split$name)
  }
  table$inputs <- representation$inputs
  list(table = table, ranges = ranges)
}

.decode_row_splits <- function(setup, path, hash) {
  table <- setup$table
  columns <- .decode_delimited_components(
    path,
    table$options,
    table$compressions[[1]],
    FALSE,
    table$representation$decoder_version
  )$components
  row_count <- length(columns[[1]]$valid)
  for (split in setup$ranges) {
    if (split$stop > row_count) {
      .abort_category("decode", paste("row range exceeds table for split", split$name))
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
    data[[split$name]] <- .delimited_frame(selected)
    for (component in selected) {
      component$name <- .split_component_name(split$name, component$name)
      components[[length(components) + 1L]] <- component
    }
  }
  list(
    data = structure(data, class = c("datamonger_dataset_splits", "list")),
    components = components,
    canonical_digest = if (hash) .canonical_sha256(components) else NULL
  )
}
