## Extra patch release

The patch release 0.3.0 I submitted earlier today contained a problem with UTF-8
encoding on ASCII systems. This has now been fixed.

## Patch release

This is a patch release in response to build failures on fedora and the M1mac
builders
(<https://cran.r-project.org/web/checks/check_results_datamonger.html>). I've
updated `Makevars` and the build scripts and confirmed that this fixes the
failures on fedora and MacOS machines from rhub.

## R CMD check results

0 errors, 0 warnings, 0 notes
