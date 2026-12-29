library(testthat)
library(datamonger)

FileReporter <- R6::R6Class(
  "FileReporter",
  inherit = CheckReporter,
  public = list(
    start_file = function(filename) {
      cat(filename, "\n", file = Sys.getenv("DM_TEST_LOG"), append = TRUE)
    },
    start_test = function(context, test) {
      cat("START", test, "\n", file = Sys.getenv("DM_TEST_LOG"), append = TRUE)
    },
    add_result = function(context, test, result) {
      if (!inherits(result, "expectation_success")) {
        cat(class(result)[1], conditionMessage(result), "\n",
            file = Sys.getenv("DM_TEST_LOG"), append = TRUE)
      }
      super$add_result(context, test, result)
    }
  )
)
pattern <- Sys.getenv("DM_FILTER", unset = "")
test_check("datamonger", reporter = FileReporter$new(),
           filter = if (nzchar(pattern)) pattern else NULL)
