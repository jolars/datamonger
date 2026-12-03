# Adult

Adult is a binary classification dataset extracted from the 1994 U.S. Census
database. Each row describes one person. The `income` column records whether
annual income exceeded $50,000, with labels `>50K` and `<=50K`.

  | File           | UCI source   | Rows   |
  | -------------- | ------------ | -----: |
  | `train.csv.gz` | `adult.data` | 32,561 |
  | `test.csv.gz`  | `adult.test` | 16,281 |

Both files contain the same 15 columns.

  | Column           | Type    | Meaning                              |
  | ---------------- | ------- | ------------------------------------ |
  | `age`            | Integer | Age in years                         |
  | `workclass`      | String  | Employment class                     |
  | `fnlwgt`         | Integer | Final Census survey weight           |
  | `education`      | String  | Education level                      |
  | `education-num`  | Integer | Numeric encoding of education level  |
  | `marital-status` | String  | Marital status                       |
  | `occupation`     | String  | Occupation                           |
  | `relationship`   | String  | Relationship within the household    |
  | `race`           | String  | Race category recorded by the source |
  | `sex`            | String  | Sex category recorded by the source  |
  | `capital-gain`   | Integer | Capital gains                        |
  | `capital-loss`   | Integer | Capital losses                       |
  | `hours-per-week` | Integer | Hours worked per week                |
  | `native-country` | String  | Country of origin                    |
  | `income`         | String  | Annual income class                  |

A `?` marks a missing value in `workclass`, `occupation`, or `native-country`.
The default classification task uses `income` as its target and leaves `fnlwgt`
available separately as a survey weight. The other 13 columns are predictors.

Datamonger kept all records in their original order and splits. It added column
headers and gzip compression, removed spaces after separators and periods after
the test labels, and omitted the source files' preamble and blank lines.

The data are licensed under [CC BY
4.0](https://creativecommons.org/licenses/by/4.0/). Credit Barry Becker and
Ronny Kohavi and cite the original dataset when reusing the files.

Becker, B., & Kohavi, R. (1996). *Adult* \[Dataset\]. UCI Machine Learning
Repository. [doi:10.24432/C5XW20](https://doi.org/10.24432/C5XW20).
