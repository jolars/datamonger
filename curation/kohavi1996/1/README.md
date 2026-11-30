# Maintaining the Adult conversion

The curated identity is `datamonger:kohavi1996@1`, after Ron Kohavi’s 1996
[paper](https://cdn.aaai.org/KDD/1996/KDD96-033.pdf). The source is UCI Adult,
credited to Barry Becker and Ronny Kohavi. See [DATASET.md](DATASET.md) for
the dataset description and [RIGHTS.md](RIGHTS.md) for the source terms.
The [Zenodo deposit](https://doi.org/10.5281/zenodo.24696966) is public.
[zenodo-record.json](zenodo-record.json) records the verified anonymous downloads.

Run from the repository root in its devenv shell with a new output directory
outside the checkout.

```console
uv run --project packages/python python curation/kohavi1996/1/prepare.py /tmp/adult-reproduction
```

Append `--archive /path/to/adult.zip` to reuse a downloaded copy. The script
checks the archive size and SHA-256, then writes `train.csv.gz`,
`test.csv.gz`, the deposit README, and `deposit.json`. Both files use gzip
level 6 and a zero modification time. The deposit contains the two CSV files
and the dataset README. [preparation.json](preparation.json) records the source
and artifact hashes, label counts, missing-value counts, and verification results.

The registry recipe uses `named-splits` version 1 with two `delimited-text`
version 1 children. Use the same column order and types in both splits. Keep
the original question-mark missing token and the same classification roles
in each split. After publication, run `dm-add` with the anonymous,
version-specific Zenodo file URLs and compare the reported columns, split
sizes, missing counts, and labels with the source.
