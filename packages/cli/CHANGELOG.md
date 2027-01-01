# Changelog

## [0.18.1](https://github.com/jolars/datamonger/compare/datamonger-v0.18.0...datamonger-v0.18.1) (2027-01-01)

### Bug Fixes

- **deps:** update rust crate jsonschema to 0.68 (#168) ([`c7a2252`](https://github.com/jolars/datamonger/commit/c7a2252c04e6b88e29eeeb676192f0a71c80dcad))
- **deps:** update rust crate jsonschema to 0.67 (#161) ([`c0d733f`](https://github.com/jolars/datamonger/commit/c0d733ff7535138cb83ac5380712199c87d74bf3))

## [0.18.0](https://github.com/jolars/datamonger/compare/datamonger-v0.17.0...datamonger-v0.18.0) (2026-12-15)

### Features

- bundle registry 1.15.0 (#151) ([`85b1a89`](https://github.com/jolars/datamonger/commit/85b1a89586199025d9c19517ca715cf805eecd42))
- support bundled artifacts in the CLI ([`31a6fca`](https://github.com/jolars/datamonger/commit/31a6fca310d69655b8422a349871f742ea6d5a51))

## [0.17.0](https://github.com/jolars/datamonger/compare/datamonger-v0.16.0...datamonger-v0.17.0) (2026-12-14)

### Features

- bundle registry 1.14.0 (#143) ([`876bfc1`](https://github.com/jolars/datamonger/commit/876bfc1f135ac41274c09554618e34ebf6eaa2bd))

## [0.16.0](https://github.com/jolars/datamonger/compare/datamonger-v0.15.0...datamonger-v0.16.0) (2026-12-13)

### Breaking changes

- export decoded datasets from `fetch` ([`6a26196`](https://github.com/jolars/datamonger/commit/6a261967ba63991f293a5284de8ee86da54b3c6e))

### Features

- specify and export sparse LIBSVM row splits ([`39349fe`](https://github.com/jolars/datamonger/commit/39349fe8b331bff394f8ef999aecb20349b022ef))
- export graphs and hypergraphs from `fetch` ([`7e0bb1b`](https://github.com/jolars/datamonger/commit/7e0bb1b058a756af2cdab2ce59ade293caf6b8ae))
- export dense datasets as NumPy arrays ([`6a60164`](https://github.com/jolars/datamonger/commit/6a601643f5351a1d14baeb3b5f2cd82a5591c9c5))
- export decoded datasets from `fetch` ([`6a26196`](https://github.com/jolars/datamonger/commit/6a261967ba63991f293a5284de8ee86da54b3c6e))
- accept dense text splits in registry schema 15 ([`ac1f650`](https://github.com/jolars/datamonger/commit/ac1f6507caa56652047cc49232760711d3ec782b))
- accept registry schema 15 in the CLI ([`ac492c9`](https://github.com/jolars/datamonger/commit/ac492c937e95c538279f6e529237a71d88527d42))

### Bug Fixes

- upgrade the CLI to Parquet 59 ([`5cdd270`](https://github.com/jolars/datamonger/commit/5cdd270a046907f831a65f806b30c2ffd011a6e7)), refs [#130](https://github.com/jolars/datamonger/issues/130)
- **deps:** update rust crate jsonschema to 0.66 (#140) ([`629979a`](https://github.com/jolars/datamonger/commit/629979ab0d64addd61ac8bf9ee931d56ce8a65f2))

### Dependencies

- updated crates/datamonger-core to v0.9.0

## [0.15.0](https://github.com/jolars/datamonger/compare/datamonger-v0.14.0...datamonger-v0.15.0) (2026-12-11)

### Features

- accept sparse ARFF manifests in the CLI ([`113d835`](https://github.com/jolars/datamonger/commit/113d8358b77d62b29807b24603d7f75c83661e7c))

## [0.14.0](https://github.com/jolars/datamonger/compare/datamonger-v0.13.0...datamonger-v0.14.0) (2026-12-10)

### Features

- add CLI artifact store staging and reads ([`4533010`](https://github.com/jolars/datamonger/commit/453301010c47fd7577fa8ef3fe5f88e90a576187))

### Bug Fixes

- **cli:** identify download requests as Datamonger ([`6e30c53`](https://github.com/jolars/datamonger/commit/6e30c534e0c4d776d0ddc7b58bb27f28ed990b39))
- **deps:** update rust crate jsonschema to 0.65 (#120) ([`d7f5e49`](https://github.com/jolars/datamonger/commit/d7f5e4988499b8df68b47a25d1fe6ce6e4fdee93))
- **deps:** update rust crate sha2 to v0.11.3 (#123) ([`9065057`](https://github.com/jolars/datamonger/commit/90650573f53d4c18dc9e5231524ba9bd0c32d6dd))

## [0.13.0](https://github.com/jolars/datamonger/compare/datamonger-v0.12.0...datamonger-v0.13.0) (2026-12-07)

### Features

- bundle registry 1.12.0 (#108) ([`48cd0d9`](https://github.com/jolars/datamonger/commit/48cd0d997027961ecb3830efef3ea0cba43ffe68))

## [0.12.0](https://github.com/jolars/datamonger/compare/datamonger-v0.11.0...datamonger-v0.12.0) (2026-12-06)

### Features

- bundle registry 1.11.0 (#105) ([`515c9d6`](https://github.com/jolars/datamonger/commit/515c9d64a5f4e96a18276695e55fa61d669e74ae))
- ship CLI man pages and shell completions ([`feb292b`](https://github.com/jolars/datamonger/commit/feb292bcb37548d25c8bb2d180464a54cca823bc))

## [0.11.0](https://github.com/jolars/datamonger/compare/datamonger-v0.10.0...datamonger-v0.11.0) (2026-12-05)

### Features

- accept ExpressionSet workspace manifests ([`b97f255`](https://github.com/jolars/datamonger/commit/b97f255789d635d8b9936598a11a7f3cdf49bce4))
- validate GEO table manifests in the CLI ([`a919625`](https://github.com/jolars/datamonger/commit/a919625ea89916edb50fdf2646cbebb13a41941d))
- validate HDF5 manifests in the CLI ([`1fbc31a`](https://github.com/jolars/datamonger/commit/1fbc31a354d2cc5195f395a2796067663278967e))
- validate hyperedge list manifests in the CLI ([`bfc4ad3`](https://github.com/jolars/datamonger/commit/bfc4ad3ba7ae84cb623e24d4dd5c866a06ff82ce))
- validate NumPy array recipes in the CLI ([`bf2bfc4`](https://github.com/jolars/datamonger/commit/bf2bfc4fc2a4fe1f8601564efc9eb1eb1fc69e50))
- validate literal-tab recipes in the CLI ([`b8df79b`](https://github.com/jolars/datamonger/commit/b8df79b91c0cacb4cdcc1aff84c06c373154b20d))
- validate the LIBSVM v3 Sector layout in the CLI ([`da55574`](https://github.com/jolars/datamonger/commit/da55574b83a543aa175b6cd5878c8d6ec85e6697))
- accept LIBSVM version 3 registry entries in the CLI ([`b436308`](https://github.com/jolars/datamonger/commit/b436308bab8d766fbcd862d30b24f74eb09169f8))
- fetch and export TAR artifacts in the CLI ([`8a13381`](https://github.com/jolars/datamonger/commit/8a13381351e0edaa1f466632873885cffd7fbde7))
- fetch and export XZ artifacts in the CLI ([`f89575c`](https://github.com/jolars/datamonger/commit/f89575c684d01b8f8ed7f8c079146b3342226484))
- fetch Parquet artifacts in the CLI ([`6fd1606`](https://github.com/jolars/datamonger/commit/6fd16061c35a37893e8ed079ae11ff5e1fe73378))
- fetch XLSX artifacts in the CLI ([`bdafe6d`](https://github.com/jolars/datamonger/commit/bdafe6d904eb2876178d0f9a09ec04da1297213b))
- fetch R workspace artifacts in the CLI ([`fe41f60`](https://github.com/jolars/datamonger/commit/fe41f60a6e39e5d6bfa03a46b1c4f5993ec97f31))
- fetch RDS artifacts in the CLI ([`8245d57`](https://github.com/jolars/datamonger/commit/8245d57ae5965d234707ab28388e3a0580b7b2e8))
- allow curated dataset shorthand in the CLI ([`e960d88`](https://github.com/jolars/datamonger/commit/e960d88253ac330702f302ae187e78d17c2ade34))

### Bug Fixes

- name the AHORN decoder for its format ([`365743c`](https://github.com/jolars/datamonger/commit/365743c704174eb1381386275bb3b0078aa58e5d))

## [0.10.0](https://github.com/jolars/datamonger/compare/datamonger-v0.9.0...datamonger-v0.10.0) (2026-12-01)

### Features

- bundle registry 1.10.0 (#95) ([`e2b2983`](https://github.com/jolars/datamonger/commit/e2b29835425090201bf737e6f544a2be4c84bfac))
- bundle registry 1.9.0 (#93) ([`9545f4c`](https://github.com/jolars/datamonger/commit/9545f4cfac9d0612e9316fde68e96f04c360526d))

## [0.9.0](https://github.com/jolars/datamonger/compare/datamonger-v0.8.0...datamonger-v0.9.0) (2026-11-30)

### Features

- support registry schema 12 in the CLI ([`5f3721e`](https://github.com/jolars/datamonger/commit/5f3721e4ade5ffe49d9760f957f0a1b978c450eb))
- support ZIP artifacts in the CLI ([`58d96b0`](https://github.com/jolars/datamonger/commit/58d96b04fcdb598bf7e03c9ed3cd7f405ba3c49a))
- support registry schema 10 in the CLI ([`7d22eb1`](https://github.com/jolars/datamonger/commit/7d22eb1d3e6cb53bbcbbb4278a57e7ec3a920b09))

## [0.8.0](https://github.com/jolars/datamonger/compare/datamonger-v0.7.0...datamonger-v0.8.0) (2026-11-27)

### Features

- support schema 9 in the CLI ([`55d35b5`](https://github.com/jolars/datamonger/commit/55d35b578d44945f4ce9f88a20ec47ff7f90f462))

## [0.7.0](https://github.com/jolars/datamonger/compare/datamonger-v0.6.0...datamonger-v0.7.0) (2026-11-23)

### Features

- bundle registry 1.7.0 (#74) ([`ec6d033`](https://github.com/jolars/datamonger/commit/ec6d0331ba80541737bedaf8a96207461529cafe))

## [0.6.0](https://github.com/jolars/datamonger/compare/datamonger-v0.5.0...datamonger-v0.6.0) (2026-11-22)

### Features

- support schema 8 registries in the CLI ([`2b90a41`](https://github.com/jolars/datamonger/commit/2b90a416f4cd1a35b188693509d57e89f7a70a56))
- improve CLI terminal output ([`3e2c211`](https://github.com/jolars/datamonger/commit/3e2c2110894cdfe853a09363de3abc24b5340ce7))

## [0.5.0](https://github.com/jolars/datamonger/compare/datamonger-v0.4.0...datamonger-v0.5.0) (2026-11-20)

### Features

- bundle registry 1.6.0 (#61) ([`a06f5af`](https://github.com/jolars/datamonger/commit/a06f5aff52d81f710c4342e50aa12d26767ba68f))

### Bug Fixes

- use a fixed index for CLI schema checks ([`e33684f`](https://github.com/jolars/datamonger/commit/e33684fefa4ed612d0a349dc8f55eb63cf2b4b48)), refs [#61](https://github.com/jolars/datamonger/issues/61)

## [0.4.0](https://github.com/jolars/datamonger/compare/datamonger-v0.3.0...datamonger-v0.4.0) (2026-11-19)

### Features

- validate delimited-text v2 manifests in the CLI ([`db42d44`](https://github.com/jolars/datamonger/commit/db42d44dcd5eb2f8d02d1d8bd9cf82ab577c3690))

## [0.3.0](https://github.com/jolars/datamonger/compare/datamonger-v0.2.0...datamonger-v0.3.0) (2026-11-02)

### Features

- bundle registry 1.4.0 (#27) ([`cbce1ad`](https://github.com/jolars/datamonger/commit/cbce1ade915e61aede10d65d8d0fa16169e94a11))

## [0.2.0](https://github.com/jolars/datamonger/compare/datamonger-cli-v0.1.0...datamonger-cli-v0.2.0) (2026-10-27)

### Features
- **registry:** add Madelon with LIBSVM decoder v2 ([`9b07dd2`](https://github.com/jolars/datamonger/commit/9b07dd2196037442ea0bbd88ef2c3bed7dc212da))
- bundle registry 1.3.0 (#22) ([`ea697d3`](https://github.com/jolars/datamonger/commit/ea697d377befc316983d3294bb7880de95ace527))
- support named dataset splits ([`72dbdf9`](https://github.com/jolars/datamonger/commit/72dbdf9f489934218867f5c69d665448363d853e))
- **registry:** record preprocessing metadata ([`c10b300`](https://github.com/jolars/datamonger/commit/c10b30057163e9e062e8a78ba534d19f161d1896))
- add dataset citations and `cite_data()` ([`33c2805`](https://github.com/jolars/datamonger/commit/33c280542886c1a4d1c8a14dc7664b647d96e138))
- bundle registry 1.2.0 (#17) ([`bebb89d`](https://github.com/jolars/datamonger/commit/bebb89d6f2f43b4d4f58d1e54574b268d8fd633e))
- automate registry bundle update PRs ([`c1e587b`](https://github.com/jolars/datamonger/commit/c1e587b6ef9189dbeebf4d3545689790449df566))
- bundle stable registry in all clients ([`1ea6a3e`](https://github.com/jolars/datamonger/commit/1ea6a3e122c617b32515ced7f1f6aa65cfca5421))
- add standalone Rust CLI ([`0cc069c`](https://github.com/jolars/datamonger/commit/0cc069c2559c40af8c14423b74303646f597bf20))

### Bug Fixes
- preserve CLI fixture bytes on Windows ([`a905572`](https://github.com/jolars/datamonger/commit/a90557285b29bacdf64eb854d2a715c64dab6b6d))
