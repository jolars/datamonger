# Datamonger documentation

Diplodocus builds the site at <https://datamonger.dev/> from authored guides,
Python, R, and Julia API sources, and R package documents. Nine concepts connect
equivalent operations across all three language clients.

On every documentation build, Diplodocus uses clapdown to render the CLI's clap
definitions as the [command-line
reference](https://datamonger.dev/cli-reference).

## Local preview

Enter Datamonger's `devenv shell` for the locked Diplodocus CLI, Python, R,
Julia, and the package dependencies. Run `devenv update diplodocus` to refresh
the local input. To test a neighboring checkout instead, enter:

```sh
devenv --override-input diplodocus path:../diplodocus shell
```

The shell prepares the Python environment. Install Sphinx in that environment,
instantiate the Julia project, and compile the R client's native extension
before the first build or after changing its dependencies or C code:

```sh
uv pip install sphinx
mkdir -p /tmp/datamonger-docs-library
julia tools/dm_julia_core.jl
julia --project=packages/julia -e 'using Pkg; Pkg.instantiate()'
R CMD INSTALL --library=/tmp/datamonger-docs-library packages/r
npm ci --ignore-scripts --prefix documentation
python tools/dm_catalog.py
diplodocus serve
```

Open <http://127.0.0.1:8000/>. Pass `--port 8002` to choose another port.
`task docs:serve` starts the same preview on port 8001. Diplodocus rebuilds when
declared inputs change. Rerun the catalog generator after changing the bundled
registry snapshot. The live download availability report is served by the
deployed Cloudflare Worker.

`build` and `serve` validate sources, complete Julia's generated error types
through the prepared runtime, execute Python and Julia API doctests, and use
native R for package documents and examples. Run
`diplodocus build --output documentation/site` to write the deployment files.

The R [getting started vignette](../packages/r/vignettes/introduction.Rmd)
introduces dataset discovery, retrieval, citations, reproducibility, and
caching. Metadata examples use the bundled registry with `offline = TRUE`.
Download examples and the code that depends on them use `eval = FALSE`, so
building the article makes no network requests. The README and authored Markdown
guide examples remain illustrative.

`R CMD build packages/r` renders the standard R vignette with knitr, rmarkdown,
and Pandoc, which are included in the repository's devenv environment.
Diplodocus executes the same source with its native knitr collector.

The Julia package's [offline data
workflow](../packages/julia/tutorials/offline-workflow.md) and [reproducibility
guide](../packages/julia/tutorials/reproducibility.md) are mounted under its
`tutorials/` section by the `julia-tutorials` content collection. Diplodocus
runs the offline walkthrough’s Documenter examples in a shared Julia session and
renders their results. The examples use checked-in fixtures and a temporary
cache. The final examples that fetch public datasets use ordinary Julia fences
and remain illustrative during site builds.

The Python and Julia `cache_info` doctests inspect fresh temporary directories
and verify that an empty cache has no entries or bytes. They make no network
requests and leave the user's cache untouched. API doctest failures prevent
publication. Ordinary Markdown fences in the README and guides remain
illustrative.

## Dataset catalog

`python tools/dm_catalog.py` writes Markdown pages and publishable JSON under
`documentation/generated/datasets/`. Generate it before building the site. The
generator reads the clients' bundled selector in
`packages/cli/assets/selector.json`, verifies the checked-in index against its
digest and schemas, and makes no network requests. The catalog follows client
registry updates rather than pending registry release PRs. Use `--selector PATH`
to preview another checked-in snapshot.

Diplodocus renders the generated Markdown under `/datasets/`, including a
complete table of default dataset versions that works without JavaScript. The
browser loads a compact JSON projection and self-hosted MiniSearch only when
visitors open the catalog. Filters and sorting persist in the query string.
Numeric filters must match the same task and split; missing task metadata does
not imply unsupervised learning. Detail pages include pinned retrieval examples,
metadata, and links to other versions in the selected registry. Long component
lists are summarized in HTML and remain complete in each downloadable JSON
record.

Generated catalog files are never edited manually. The generator removes only
stale files listed in its previous output inventory. No dataset artifact is
downloaded or included in the website.

The [dataset availability
workflow](../.github/workflows/dataset-availability.yml) probes the catalog's
bundled snapshot daily at 03:17 UTC and when the bundle changes. It requests one
byte from each distinct location and publishes the results at
`/datasets/availability.json`. The catalog shows all-time availability for each
listed version. Dataset pages also show availability over the 30 days ending
at the last check. A check succeeds if every artifact has a reachable download
location. Scores use conclusive checks across registry releases for the same
dataset version. The latest status is shown for up to 48 hours after the check.
Clients verify full files when they download them.

Generator regression tests run as part of `devenv test`. After generating the
catalog, run the browser tests with:

```sh
cd documentation
npx --no-install playwright install chromium
npm run test:catalog
```

The tests start `diplodocus serve` automatically. To use a system Chromium on
NixOS, set `DM_CHROMIUM_PATH` to its executable. Set `DM_DOCS_TEST_URL` to test
an already running local preview. CI runs the browser tests before checking the
Worker package and deploying the site.

## Publishing

The [Documentation workflow](../.github/workflows/documentation.yml) builds with
a pinned setup action and CLI release and checks the Cloudflare package on pull
requests. Each push to `main` deploys the generated files as Worker static
assets to `datamonger.dev`. A manual workflow dispatch from `main` can retry a
failed deployment. The site requires no running Datamonger client or dataset
source.

The availability workflow commits each report to
`automation/dataset-availability` and uses that branch's history to summarize
previous checks. The Worker serves the latest report independently of site
deploys. Run **Dataset availability** from `main` to refresh it manually.
The [weekly canary](../.github/workflows/upstream-verification.yml) continues to
verify artifact digests and decoded values.

Set these GitHub repository secrets before the first deployment:

- `CLOUDFLARE_ACCOUNT_ID`: the ID of the Cloudflare account containing the
  `datamonger.dev` zone.
- `CLOUDFLARE_API_TOKEN`: an API token with Workers Editor access in that
  account and Workers Routes Write access to the `datamonger.dev` zone.

Cloudflare creates the DNS record and certificate when the Worker custom domain
is attached. The zone must be active in the selected account, and the hostname
must not have a conflicting CNAME record. See Cloudflare's [custom domain
guide](https://developers.cloudflare.com/workers/configuration/routing/custom-domains/)
and [Worker
permissions](https://developers.cloudflare.com/workers/authorization/workers/).

To validate a local static build with the pinned Wrangler version, run:

```sh
cd documentation
npm ci --ignore-scripts
npx --no-install wrangler deploy --dry-run
```

`documentation/` is used because the repository ignores `docs/` for pkgdown.
