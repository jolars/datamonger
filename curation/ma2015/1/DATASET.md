# Merck LOGD and 3A4 regression benchmarks

These two benchmarks were originally released by Junshui Ma, Robert P. Sheridan,
Andy Liaw, George E. Dahl, and Vladimir Svetnik as supporting data for their
2015 study of quantitative structure–activity relationships. This Datamonger
repack contains the original training and test files for LOGD and 3A4, with one
gzip file per split.

  | File                             | Rows   | Descriptor columns |
  | -------------------------------- | -----: | -----------------: |
  | `LOGD_training_disguised.csv.gz` | 37,388 |              8,623 |
  | `LOGD_test_disguised.csv.gz`     | 12,406 |              6,797 |
  | `3A4_training_disguised.csv.gz`  | 37,241 |              9,177 |
  | `3A4_test_disguised.csv.gz`      | 12,338 |              6,873 |

Each table also includes `MOLECULE`, an anonymized compound identifier, and
`Act`, the numeric regression target. LOGD reports logD measured by
high-performance liquid chromatography. 3A4 reports cytochrome P450 3A4
inhibition as negative log10 of IC50 in mol/L. Each split has its own set of
anonymized molecular descriptor columns.

## Preparation

Datamonger extracted the four CSV members from the original Deflate64 ZIP using
Info-ZIP UnZip and compressed each with GNU gzip 1.14 using `gzip -n -6 -c`.
Each decompressed CSV matches its source member byte for byte.

Original archive SHA-256

```text
18419e31ad3ad7f1375ebbf262b54baabd65d27a226c5344471e16911e24bff8
```

Repacked file SHA-256 checksums

```text
672484aef4d170bda4dbd2a6ae8125b8e1ebc41ec91207af9570e2ea82c5db9f  LOGD_training_disguised.csv.gz
fb38085c3f7fdf77076464acbc23f79aad7f4d3005186b14a49ae01ae7efdada  LOGD_test_disguised.csv.gz
087a9826df536efef4a551a5fa9a324ed7eea90cb42ba68f579f04981a3844e9  3A4_training_disguised.csv.gz
7e4df2def131e04e78ba6cece66b3441879322e5bc6d03b18b87456a53124371  3A4_test_disguised.csv.gz
```

## Source and terms

Ma, J., Sheridan, R. P., Liaw, A., Dahl, G. E., and Svetnik, V. (2015). *Deep
Neural Nets as a Method for Quantitative Structure–Activity Relationships*.
Journal of Chemical Information and Modeling 55(2), 263–274.
[Article](https://doi.org/10.1021/ci500747n) [ACS Figshare supplement, version
2](https://acs.figshare.com/articles/dataset/Deep_Neural_Nets_as_a_Method_for_Quantitative_Structure_Activity_Relationships/2193742/2)
[Source ZIP](https://api.figshare.com/v2/file/download/3828067)

The source and repacked data are available under [Creative Commons
Attribution–NonCommercial 4.0
International](https://creativecommons.org/licenses/by-nc/4.0/).
