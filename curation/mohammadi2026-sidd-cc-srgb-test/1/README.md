# Preparing SIDD-CC sRGB test blocks

The dataset ID is `datamonger:mohammadi2026-sidd-cc-srgb-test@1`. Download the
four files in
[`SRGB/test`](https://huggingface.co/datasets/MhdMohammadi/SIDD-CC/tree/5eb2ab6375d7f99f36b59bb5aacb46af18409412/SRGB/test)
into a source directory outside the checkout. The conversion script verifies the
size and SHA-256 of every source file.

From the repository root, run:

```sh
devenv shell -- uv run --project packages/python python \
  curation/mohammadi2026-sidd-cc-srgb-test/1/prepare.py \
  /tmp/sidd-cc-source /tmp/sidd-cc-output
```

The output directory must be new and outside the checkout. The script writes
NumPy format 1.0, checks every component against the source values through
Datamonger's decoder, and reports file and canonical SHA-256 digests. The
conversion was tested with NumPy 2.5.2 and SciPy 1.18.1.

The verified canonical form 2 SHA-256 is
`9fc11e50d1ed48bc824b5cf3a3934c9db4ba37f7eb00cbb50acf0ecf3d6d0a12`.

See [RIGHTS.md](RIGHTS.md) for the licensing evidence and
[DATASET.md](DATASET.md) for the dataset documentation staged as `README.md`.
The [Zenodo deposit](https://doi.org/10.5281/zenodo.24933427) contains the
converted arrays, the original scene table, and the MIT license. The [deposit
receipt](zenodo-record.json) records the verified public file hashes.
