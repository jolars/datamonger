# Preparing UCI Seeds

Run the recipe with the repository's Python environment. It checks the SHA-256
and size of the official UCI file, then converts its tab-delimited records to a
headered CSV without changing any values. The gzip CSV and offline store are
written outside the working tree alongside attribution and the Zenodo plan.

```sh
python curation/charytanowicz2010/1/prepare.py /tmp/datamonger-seeds-deposit
```

Pass `--source /path/to/seeds_dataset.txt` to reuse a local copy. The recipe and
the format of the deposit are documented in [DATASET.md](DATASET.md).

The [versioned Zenodo deposit](https://doi.org/10.5281/zenodo.25229582) carries
the UCI license and attribution. All three anonymous downloads matched the
staged files. See [the deposit receipt](zenodo-record.json) for the file URLs
and SHA-256 digests.
