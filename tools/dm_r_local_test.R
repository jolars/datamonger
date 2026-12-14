# Run from packages/r with the local core configured by dm_r_local.py.
lib <- tempfile("datamonger-r-")
dir.create(lib)
callr::rcmd(
  "INSTALL",
  c("--preclean", "-l", lib, "."),
  show = TRUE,
  fail_on_status = TRUE
)

# Load the DLL through R's native routine registration.
.libPaths(c(lib, .libPaths()))
testthat::test_local(".", load_package = "installed")
