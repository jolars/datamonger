# datamonger 0.4.0

## Features

- bundle registry 1.15.0 (#151) ([`85b1a89`](https://github.com/jolars/datamonger/commit/85b1a89586199025d9c19517ca715cf805eecd42))

## Bug fixes

- vendor `datamonger-core` 0.9 for R ([`6407a80`](https://github.com/jolars/datamonger/commit/6407a80d9d6a569d78bf360ff027236093599952)), refs [#154](https://github.com/jolars/datamonger/issues/154)

# datamonger 0.3.1

## Bug fixes

- preserve UTF-8 in R registry JSON ([`9284c4a`](https://github.com/jolars/datamonger/commit/9284c4a4da8c7b6adf1f20db5214d8543e1ce4ff))

# datamonger 0.3.0

## Features

- bundle registry 1.14.0 (#143) ([`876bfc1`](https://github.com/jolars/datamonger/commit/876bfc1f135ac41274c09554618e34ebf6eaa2bd))
- decode sparse row splits in R ([`d2f0110`](https://github.com/jolars/datamonger/commit/d2f011080c48d454dfe8431e6312c344ed4b26fc))
- fetch dense text splits in R ([`c1ad5a4`](https://github.com/jolars/datamonger/commit/c1ad5a4f55ac5bc5a3a11ae1231566e95d95b29e))
- accept registry schema 15 in R ([`9d1883f`](https://github.com/jolars/datamonger/commit/9d1883f27406588da691c4fa6faecfd40719c256))
- fetch sparse ARFF datasets in R ([`1f5607d`](https://github.com/jolars/datamonger/commit/1f5607d7f837d5969e98f11920866d9d363f480d))
- add R artifact store staging and reads ([`d70850a`](https://github.com/jolars/datamonger/commit/d70850a284e0b37bf5df5802aaaf0986d01fbc8b))
- bundle registry 1.12.0 (#108) ([`48cd0d9`](https://github.com/jolars/datamonger/commit/48cd0d997027961ecb3830efef3ea0cba43ffe68))
- bundle registry 1.11.0 (#105) ([`515c9d6`](https://github.com/jolars/datamonger/commit/515c9d64a5f4e96a18276695e55fa61d669e74ae))
- fetch GEO tables in R ([`6db4de3`](https://github.com/jolars/datamonger/commit/6db4de3088551ce559ecfa7ee9b5008cf8e9810f))
- fetch HDF5 arrays in R ([`e9442b4`](https://github.com/jolars/datamonger/commit/e9442b4b339838d9f4deb7165711378453d3933f))
- fetch hyperedge lists in R ([`e6bc400`](https://github.com/jolars/datamonger/commit/e6bc40027b5e215e17cb0caf5a9846fd26120cf4))
- fetch NumPy arrays in R ([`24d4805`](https://github.com/jolars/datamonger/commit/24d4805fd9185afdbedf5ab7c9b8f6c5919ac5df))
- decode literal-tab tables in R ([`9aabda1`](https://github.com/jolars/datamonger/commit/9aabda14b569823f5fdb69d1ab9191aed228894a))
- decode the LIBSVM v3 Sector layout in R ([`cd95c29`](https://github.com/jolars/datamonger/commit/cd95c29128dea9a5d3473a14530a5e0ce7327cb4))
- decode LIBSVM version 3 in R ([`a54d206`](https://github.com/jolars/datamonger/commit/a54d20617f857f82cb3fe789abcc785d46b8c019))
- decode named TAR members in R ([`b55cd28`](https://github.com/jolars/datamonger/commit/b55cd289a5a7f1046bc53251feb2888928062ece))
- decode XZ artifacts in R with the local core ([`5b76d18`](https://github.com/jolars/datamonger/commit/5b76d18df3496cd75ff9e71943242773a0c78658))
- fetch Parquet datasets in R ([`9275729`](https://github.com/jolars/datamonger/commit/9275729ac44e087916ef4619b0e0cb77db257819))
- fetch XLSX datasets in R ([`bd0c7b8`](https://github.com/jolars/datamonger/commit/bd0c7b84d6f5688607c55f73967566c0d83685fc))
- fetch R workspace datasets in R ([`40b521b`](https://github.com/jolars/datamonger/commit/40b521bb1de2bd6083d217eb911341c085d27a3b))
- fetch RDS datasets in R ([`713ba6a`](https://github.com/jolars/datamonger/commit/713ba6a02baf83b63cc279a9d99d2897b6c6dd17))
- allow curated dataset shorthand in R ([`b3786a4`](https://github.com/jolars/datamonger/commit/b3786a436daa1fc93db095c23b76e9f5e76be887))
- bundle registry 1.10.0 (#95) ([`e2b2983`](https://github.com/jolars/datamonger/commit/e2b29835425090201bf737e6f544a2be4c84bfac))
- bundle registry 1.9.0 (#93) ([`9545f4c`](https://github.com/jolars/datamonger/commit/9545f4cfac9d0612e9316fde68e96f04c360526d))
- support native Windows ARM64 builds in R ([`11dc73d`](https://github.com/jolars/datamonger/commit/11dc73d3c16e573efbf85381967d105df6307750))
- decode named row-range splits in R ([`7cdb71a`](https://github.com/jolars/datamonger/commit/7cdb71a9edaa2dc88d05ce19d9faa2e0b987d707))
- decode ZIP artifact members in R ([`45b15f1`](https://github.com/jolars/datamonger/commit/45b15f19eb94bbd9d4fb7d82db2a551a3d0130b3))
- fetch headerless delimited tables in R ([`eb2a25f`](https://github.com/jolars/datamonger/commit/eb2a25ffe4b81597a51bf541581d906482dab2b0))
- fetch sparse label joins in R ([`10bf049`](https://github.com/jolars/datamonger/commit/10bf0491627818e10965aa9aca0d0e50c8025b88))
- bundle registry 1.7.0 (#74) ([`ec6d033`](https://github.com/jolars/datamonger/commit/ec6d0331ba80541737bedaf8a96207461529cafe))
- fetch graphs and hypergraphs in R ([`09c325f`](https://github.com/jolars/datamonger/commit/09c325fb9ddd823acaaa61a9cc5113c21a0383f9))
- **r:** update datamonger_core to 0.4 ([`40d5c50`](https://github.com/jolars/datamonger/commit/40d5c500af707fa80333da91cdff8bbe8bd4ba48))

## Bug fixes

- use bundled R wrappers during package installation ([`aeb2821`](https://github.com/jolars/datamonger/commit/aeb2821adb1178640fb4064d131404b3d8e7c109))
- **r:** allow long-running downloads that make progress ([`d279152`](https://github.com/jolars/datamonger/commit/d27915224201c963a09f3e453b1ec1b23da3014f))
- **r:** identify download requests as Datamonger ([`cee46c7`](https://github.com/jolars/datamonger/commit/cee46c7965f700902061e394308d17f6b80754ba))
- name the AHORN decoder for its format ([`365743c`](https://github.com/jolars/datamonger/commit/365743c704174eb1381386275bb3b0078aa58e5d))

# datamonger 0.2.0

## Features

- bundle registry 1.6.0 (#61) ([`a06f5af`](https://github.com/jolars/datamonger/commit/a06f5aff52d81f710c4342e50aa12d26767ba68f))
- bundle registry 1.5.0 (#50) ([`fdd31af`](https://github.com/jolars/datamonger/commit/fdd31af49564d01450fe3af5f6d28d4cf4259557))
- fetch SVMLight ranking datasets in R ([`bdfaced`](https://github.com/jolars/datamonger/commit/bdfacedbd31eefd6294ac421a6dfd32da6fcdf98))
- fetch multilabel LIBSVM datasets in R ([`1403eb0`](https://github.com/jolars/datamonger/commit/1403eb0cfd36f9b6287efa01bd14e219d6e5866a))
- fetch semicolon-delimited datasets in R ([`9df4e6c`](https://github.com/jolars/datamonger/commit/9df4e6c4bbcba2830be1bc31167a40e88a5ad5f0))

## Bug fixes

- isolate staged R adapter workspace ([`ec130e5`](https://github.com/jolars/datamonger/commit/ec130e56e3ff4c8feabb4b26a9879a05a2190be3))

## Performance improvements

- skip NA assignment for complete R columns ([`6cc1bc2`](https://github.com/jolars/datamonger/commit/6cc1bc2b1b0c5bc92f6cab0d19d73dbeca041be7))

# datamonger 0.1.0

## Features

- bundle registry 1.4.0 (#27) ([`cbce1ad`](https://github.com/jolars/datamonger/commit/cbce1ade915e61aede10d65d8d0fa16169e94a11))
- **registry:** add Madelon with LIBSVM decoder v2 ([`9b07dd2`](https://github.com/jolars/datamonger/commit/9b07dd2196037442ea0bbd88ef2c3bed7dc212da))
- bundle registry 1.3.0 (#22) ([`ea697d3`](https://github.com/jolars/datamonger/commit/ea697d377befc316983d3294bb7880de95ace527))
- support named dataset splits ([`72dbdf9`](https://github.com/jolars/datamonger/commit/72dbdf9f489934218867f5c69d665448363d853e))
- **registry:** record preprocessing metadata ([`c10b300`](https://github.com/jolars/datamonger/commit/c10b30057163e9e062e8a78ba534d19f161d1896))
- add Rust core and migrate R backend ([`510c863`](https://github.com/jolars/datamonger/commit/510c8631bd8c063454d933d3998fe8f878a02dc1))
- add dataset citations and `cite_data()` ([`33c2805`](https://github.com/jolars/datamonger/commit/33c280542886c1a4d1c8a14dc7664b647d96e138))
- bundle registry 1.2.0 (#17) ([`bebb89d`](https://github.com/jolars/datamonger/commit/bebb89d6f2f43b4d4f58d1e54574b268d8fd633e))
- automate registry bundle update PRs ([`c1e587b`](https://github.com/jolars/datamonger/commit/c1e587b6ef9189dbeebf4d3545689790449df566))
- bundle stable registry in all clients ([`1ea6a3e`](https://github.com/jolars/datamonger/commit/1ea6a3e122c617b32515ced7f1f6aa65cfca5421))
- support qualified dataset references ([`3e9fbce`](https://github.com/jolars/datamonger/commit/3e9fbcec1ed403e32a35cf68758555421c702c19))
- publish first stable registry and specification (#7) ([`5d22864`](https://github.com/jolars/datamonger/commit/5d22864cd59002c5a74b85a781048b5c4c155807))
- default to use cache ([`5d2ae74`](https://github.com/jolars/datamonger/commit/5d2ae74d735ae3abb974ff720cd2269a4606c224))
- add R client ([`d007bc0`](https://github.com/jolars/datamonger/commit/d007bc0e501e2979fe24bacdaf28b92d052e7159))

## Bug fixes

- disable LTO for Windows R helper ([`92b4daa`](https://github.com/jolars/datamonger/commit/92b4daacf8a946e882d8941cba9cb26e152850d3))
- shorten Windows R build paths ([`14999e4`](https://github.com/jolars/datamonger/commit/14999e41fc36dbcfd4642f424be2a655216eb0b8))
- **r:** compress the bundled catalog ([`b74ce81`](https://github.com/jolars/datamonger/commit/b74ce8136f000916d88d0cbe8e5561de4e54fb7a))
- **r:** compress the bundled catalog ([`2adf7e7`](https://github.com/jolars/datamonger/commit/2adf7e7bcb5f3f8e2882d13d41d1b07e32eddb79))
- stop generating R dependency license notices ([`e4d904d`](https://github.com/jolars/datamonger/commit/e4d904daa797c4c98d64ab4e0adad9e0f22046ad))
- restore vendored Rust license notices ([`5ed00db`](https://github.com/jolars/datamonger/commit/5ed00dbdb6070a48e6149c6208a75adff98b0130))
- preserve the R adapter core dependency ([`5e9523b`](https://github.com/jolars/datamonger/commit/5e9523b650d13d6e2c1374a2de86a50f25026c3e))
