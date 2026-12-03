# Abalone

The UCI Abalone dataset contains physical measurements of 4,177 abalone from a
Tasmanian fisheries study. The prediction target is the number of shell rings.
Adding 1.5 to the ring count gives the estimated age in years.

  | Column           | Meaning                                                 |
  | ---------------- | ------------------------------------------------------- |
  | `Sex`            | UCI category: `M` (male), `F` (female), or `I` (infant) |
  | `Length`         | Longest shell measurement                               |
  | `Diameter`       | Shell diameter perpendicular to the length              |
  | `Height`         | Height with the meat in the shell                       |
  | `Whole_weight`   | Weight of the whole abalone                             |
  | `Shucked_weight` | Weight of the meat                                      |
  | `Viscera_weight` | Gut weight after bleeding                               |
  | `Shell_weight`   | Dried shell weight                                      |
  | `Rings`          | Integer shell ring count and regression target          |

UCI reports that the original measurement units were millimeters and grams. The
released numeric measurements retain the provider's scaling by 200. The provider
removed records with missing values before the UCI release.

`train.csv` contains the first 3,133 UCI records and `test.csv` contains the
final 1,044, following the benchmark split documented in [UCI's source
notes](https://archive.ics.uci.edu/ml/machine-learning-databases/abalone/abalone.names).
Datamonger split the original file at that boundary and added column headers.
The data lines retain their original bytes and order. The eight columns
preceding `Rings` are the regression features.

Nash, W., Sellers, T., Talbot, S., Cawthorn, A., and Ford, W. (1994).
[Abalone](https://doi.org/10.24432/C55C7W). UCI Machine Learning Repository. Sam
Waugh donated the data to UCI. See the [UCI dataset
page](https://archive.ics.uci.edu/dataset/1/abalone) for attribution and the [CC
BY 4.0 license](https://creativecommons.org/licenses/by/4.0/).
