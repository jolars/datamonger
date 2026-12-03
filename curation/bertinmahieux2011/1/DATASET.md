# Year Prediction MSD

Predict a song’s release year from 90 audio features computed from The Echo
Nest’s segment-level timbre vectors. Each row represents one song. The `year`
column is the integer regression target (1922–2011). `timbre_mean_01` through
`timbre_mean_12` are the 12 mean timbre values. `timbre_covariance_01` through
`timbre_covariance_78` are the 78 nonredundant covariance values in UCI’s
original order. The source contains no missing values.

- `train.csv.gz` contains the first 463,715 songs in the UCI table.
- `test.csv.gz` contains the final 51,630 songs.

UCI defines these splits so that no artist appears in both. Keep the splits when
comparing models. Datamonger added column headers, split the table at UCI’s
documented boundary, and compressed each file with gzip. The source values and
row order are preserved.

The data are licensed under [CC BY
4.0](https://creativecommons.org/licenses/by/4.0/). Credit Thierry
Bertin-Mahieux and cite the original dataset when reusing them.

Bertin-Mahieux, T. (2011). *Year Prediction MSD* \[Dataset\]. UCI Machine
Learning Repository. [doi:10.24432/C50K61](https://doi.org/10.24432/C50K61).
