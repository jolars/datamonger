# Maintaining Year Prediction MSD

The version 1 deposit is published on Zenodo. [Year Prediction MSD
deposit](https://doi.org/10.5281/zenodo.24685343)

UCI distributes the original audio features and release years as one headerless
table in a ZIP archive. The registry’s delimited-text decoder requires headers,
and the named-splits decoder takes one artifact per split. The recipe adds
headers and writes the rows across the documented boundary.

## Reproduce the deposit files

Run from the repository root in the devenv shell. Use a fresh output directory
outside the working tree.

```sh
python curation/bertinmahieux2011/1/prepare.py /tmp/yearpredictionmsd-deposit
```

Use `--archive` to reuse a downloaded copy of the UCI ZIP. The recipe checks the
source size and SHA-256 before writing any outputs. The reviewed gzip files were
produced with Python 3.14.7 and zlib 1.3.2.

UCI credits Thierry Bertin-Mahieux and licenses the source under CC BY 4.0,
which permits redistribution and adaptation with attribution. The deposit plan
links the UCI dataset DOI, credits the creator, and identifies the Datamonger
changes. [UCI source and license](https://doi.org/10.24432/C50K61)

## Review and register

The ZIP contains 515,345 records. After the headers are removed, the two
decompressed CSV files match the original records byte for byte in order. The
train and test tables have 463,715 and 51,630 rows respectively, each with 90
float64 features and one integer release-year target.

  | File           | SHA-256                                                            |
  | -------------- | ------------------------------------------------------------------ |
  | `train.csv.gz` | `4eeec4118e3348e7cafb63cedc3462b2d139a4df67afa87eede74c4349b9c5ae` |
  | `test.csv.gz`  | `6721420a97e812d2005612ce6df83dcbe2ddf9c1cc217d821c21096456e1bb17` |

`dm-add` decoded both splits and computed the canonical SHA-256
`0951dcf1fed9f9a2c21b0c44aa1a15f31667a91cff51f133e63eae805ccb0b95`.

The registry ID is `datamonger:bertinmahieux2011@1`. The deposit receipt in
`zenodo-record.json` records the license, file access, and SHA-256 digests.
Recheck the published files by running `dm-add` on the registry manifest.
