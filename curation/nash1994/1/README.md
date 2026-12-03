# Maintaining Abalone

The curated identity is `datamonger:nash1994@1`, after Warwick Nash and
colleagues' 1994 fisheries report cited in UCI's source notes. See
[DATASET.md](DATASET.md) for variable descriptions, attribution, and reuse
terms. UCI's Abalone landing page explicitly licenses the release under CC BY
4.0. The deposit retains this license and identifies the UCI dataset DOI as the
source.

Run the recipe with Python 3.11 or newer in the repository's devenv shell.
Supply a new output directory outside the checkout.

```sh
python curation/nash1994/1/prepare.py /tmp/abalone-deposit
```

Append `--source /path/to/abalone.data` to reuse a downloaded copy. The recipe
verifies the source size and SHA-256 before writing both CSVs, the public
README, and the Zenodo upload plan.

The [Zenodo deposit](https://doi.org/10.5281/zenodo.24796867) is public.
[zenodo-record.json](zenodo-record.json) records the verified anonymous
downloads. The registry representation uses `named-splits` version 1 with two
`delimited-text` version 1 children and identical regression roles.
