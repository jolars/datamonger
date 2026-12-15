test_that("the introduction shows the Seeds example without downloads", {
  article <- test_path("..", "..", "vignettes", "introduction.Rmd")
  if (!file.exists(article)) {
    article <- system.file(
      "doc",
      "introduction.Rmd",
      package = "datamonger",
      mustWork = TRUE
    )
  }
  article <- normalizePath(article, mustWork = TRUE)
  stage <- tempfile("datamonger-introduction-")
  dir.create(stage)
  previous <- setwd(stage)
  on.exit(
    {
      setwd(previous)
      unlink(stage, recursive = TRUE)
    },
    add = TRUE
  )
  stopifnot(file.copy(article, "introduction.Rmd"))
  env <- new.env(parent = globalenv())
  testthat::with_mocked_bindings(
    knitr::knit("introduction.Rmd", "article.md", envir = env, quiet = TRUE),
    download_url_to_file = function(...) {
      stop("Vignettes must not use the network")
    },
    .package = "datamonger"
  )
  expect_true(any(grepl(
    'seeds <- fetch_data("datamonger:charytanowicz2010")',
    readLines("article.md"),
    fixed = TRUE
  )))
  expect_false(exists("seeds", envir = env, inherits = FALSE))
  expect_setequal(list.files(stage), c("introduction.Rmd", "article.md"))
})
