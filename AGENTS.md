# Repository Guidelines

## Project Structure & Module Organization

The Python client lives in `packages/python`; the R and Julia clients live in
`packages/r` and `packages/julia`; the standalone Rust CLI lives in
`packages/cli`. The reusable Rust decoder lives in `crates/datamonger-core`. The
core, FFI, Python bindings, and CLI share the root Cargo workspace, lockfile,
and target directory. The FFI, CLI, Python bindings, and R adapter depend on
the published core crate from crates.io. The R adapter uses extendr, vendors
its Rust dependencies, and builds outside the workspace. Python uses PyO3 and
Maturin. Julia loads the C ABI from `Datamonger_jll`.

Python library code is under `packages/python/src/datamonger`. Hermetic tests
live beside each client. Network-dependent smoke tests live in each client's
`tests_live` directory. Dataset manifests and release indexes belong in
`registry/`; format contracts belong in `spec/`. Curated dataset recipes,
documentation, and deposit receipts belong in `curation/<name>/<version>/`;
shared tooling belongs in `tools/`. Keep maintainer instructions in `README.md`
and deposited dataset documentation in `DATASET.md`. Store source and generated
data outside the working tree. Use `tools/dm_index.py` to validate generated
registry data.

## Build, Test, and Development Commands

Enter the repository's devenv shell before development. The main quality gate
matches CI:

```sh
task test
```

`devenv test` also runs the Git hooks before delegating to `task test`. Use
`task --list` for focused checks and maintenance tasks.

See [CONTRIBUTING.md](CONTRIBUTING.md#development-environment) for focused
commands and live-source checks. Run live checks only when network access and
upstream availability are expected.

Use `dm-test-r` to test the R adapter against local core edits. Run
`task r:vendor` after updating published Rust dependencies and `task r:document`
after changing extendr bindings. See `CONTRIBUTING.md` for release ordering and
MSRV checks.

The CLI bundles stable registry assets in `packages/cli/assets`; `task test`
checks them against their selected registry release and `spec/schema`.

## Coding Style & Naming Conventions

Target Python 3.11 or newer. Use four-space indentation, Ruff formatting with an
88-character line limit, and the configured `B`, `E`, `F`, `I`, `RUF`, `SIM`,
and `UP` lint rules. Keep public APIs typed; strict mypy must pass. Use
`snake_case` for modules, functions, and variables, and `PascalCase` for types.
For R, use two-space indentation and `snake_case`; keep exported interfaces and
S3 return classes documented. For Julia, follow idiomatic four-space formatting,
use `snake_case` for functions and variables, and use `PascalCase` for types.

For new curated datasets, use `<surname><year>` with letters for paper
collisions and descriptive suffixes for distinct datasets from one paper. Follow
the [naming policy](CONTRIBUTING.md#curated-dataset-names); keep existing IDs
unchanged. For new upstream entries, prefer lowercase names and hyphenated
variant suffixes (for example, `rcv1-binary`). Preserve the provider's spelling
in `provenance.upstream_name`.

## Registry Schema and Decoder Versions

Check release tags and published registry snapshots before bumping a manifest
schema, index schema, or decoder version. Extend the latest unreleased version
in place, even if it is already on `main`. Once a version ships in a client
release or a published registry snapshot, preserve its contract and use a new
version for changes to accepted records or their meaning. Bump the index schema
when it needs to accept a new manifest version.

## Dataset curation

The primary reason to curate a dataset is to ensure a more robust storage of
the dataset, for instance depositing it on Zenodo instead of a website with an
uncertain future. But if there is a stable upstream, then generally prefer to
use that instead of depositing it ourselves.

## Testing Guidelines

Use pytest for Python, testthat for R, and `Test` for Julia. Add regression
tests beside the affected client, prefer existing fixtures, and keep routine
tests deterministic and offline. The R and Julia packages copy the small shared
corpus into their package tests; `task test` verifies those copies against
`tests/conformance`. No coverage threshold is configured; cover new branches and
failure modes directly.

## Commit & Pull Request Guidelines

Follow the repository's Conventional Commit history, such as `feat: add ...`,
`fix: validate ...`, `test: share ...`, and `docs: update ...`. Keep subjects
short and imperative. Keep commits atomic by the release areas in
`versionary.jsonc`; split independent core, FFI, client, and registry changes.
Versionary routes commit messages by changed paths, not commit scopes. Keep
independent tooling, CI, and documentation changes separate; include required
lockfile updates with the package change that owns them.

Publish core changes to crates.io before adopting them in dependent packages.
Adopt C ABI changes in Julia once the corresponding `Datamonger_jll` is
published. Bundle registry updates through the PR created after publication
and verification. See [CONTRIBUTING.md](CONTRIBUTING.md#development-environment)
for release steps.

Versionary owns package and registry release versions, changelogs, and release
commits. TagBot creates Julia client tags after General registration; Versionary
owns the other release tags. Do not bump release versions or edit generated
changelogs by hand. See `versionary.jsonc` for path exclusions.

## Maintaining this file

Keep this file for knowledge useful to almost every future agent session in this
project. Do not repeat what the codebase already shows; point to the
authoritative file or command instead. Prefer rewriting or pruning existing
entries over appending new ones. When updating this file, preserve this bar for
all agents and keep entries concise.
