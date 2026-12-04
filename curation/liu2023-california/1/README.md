# Prepare the LargeST California NumPy edition

Use the repository's devenv shell with a current native Python build. Allow at
least 30 GB free on the staging volume and enough RAM to decode one year's
matrices and validity buffers. The preparation uses h5py 3.16.0, ISA-L 1.9.1 for
gzip, and the NumPy version in the client lockfile.

```sh
uv run --project packages/python --with h5py==3.16.0 --with isal==1.9.1 \
  python curation/liu2023-california/1/prepare.py /data/largest-v1 --scratch /data
```

The output directory must be new. Pass `--year 2019` to validate a single year
in a separate output directory. Review `verification.json` and the file list in
`deposit.json` before using the configured Zenodo uploader. Review the
redistribution evidence in [RIGHTS.md](RIGHTS.md).

After publication, use the record's version-specific ID to generate the reviewed
manifests. The verifier checks the public files against the staged hashes, then
writes the five manifests to a new directory outside the checkout.

```sh
uv run --project packages/python python curation/liu2023-california/1/manifests.py \
  /data/largest-v1 RECORD_ID /data/largest-manifests
```

Add the verified manifests and select their versions in
`registry/collection.yaml`. Run the staged collection validation in the
[contribution workflow](../../../CONTRIBUTING.md#adding-or-revising-a-dataset)
before registering them. Record the version DOI and verified file hashes with
the recipe.
