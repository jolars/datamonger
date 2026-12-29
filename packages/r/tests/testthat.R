library(testthat)
library(datamonger)

FileReporter <- R6::R6Class(
  "FileReporter",
  inherit = CheckReporter,
  public = list(
    start_file = function(filename) {
      cat(filename, "\n", file = Sys.getenv("DM_TEST_LOG"), append = TRUE)
    }
  )
)
test_check("datamonger", reporter = FileReporter$new())
