# Seeds

This dataset contains seven measurements for each of 210 wheat kernels. The
authors used soft X-ray images to measure three varieties grown at the Institute
of Agrophysics of the Polish Academy of Sciences. Each variety has 70 records.

| Column | Meaning |
| --- | --- |
| `area` | Kernel area |
| `perimeter` | Kernel perimeter |
| `compactness` | Four times pi times area divided by squared perimeter |
| `kernel_length` | Kernel length |
| `kernel_width` | Kernel width |
| `asymmetry_coefficient` | Kernel asymmetry coefficient |
| `kernel_groove_length` | Length of the kernel groove |
| `variety_code` | Original integer variety code |

`seeds.csv.gz` contains a header and all source observations. Datamonger
converted the UCI text file to CSV, keeping the original values and row order.
`offline-store.tar.gz` contains the same gzip file indexed by its SHA-256,
together with this attribution.

Charytanowicz, M., Niewczas, J., Kulczycki, P., Kowalski, P., and Łukasik, S.
(2010). [Seeds](https://doi.org/10.24432/C5H30K). UCI Machine Learning Repository.
The data are available under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
See the [UCI source](https://archive.ics.uci.edu/dataset/236/seeds) and the
[original study](https://doi.org/10.1007/978-3-642-13105-9_2).
