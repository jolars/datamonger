# Changelog

## [0.9.0](https://github.com/jolars/datamonger/compare/datamonger-core-v0.8.0...datamonger-core-v0.9.0) (2026-12-12)

### Features

- decode dense integer matrices with separate labels ([`160f636`](https://github.com/jolars/datamonger/commit/160f636b0b16c83f2a649da78bf2a276f6a95ae0))

## [0.8.0](https://github.com/jolars/datamonger/compare/datamonger-core-v0.7.0...datamonger-core-v0.8.0) (2026-12-11)

### Features

- decode sparse ARFF in the shared core ([`900b74a`](https://github.com/jolars/datamonger/commit/900b74a1be7e33da9ea2c8f9ac87c2c2702788c1))

## [0.7.0](https://github.com/jolars/datamonger/compare/datamonger-core-v0.6.0...datamonger-core-v0.7.0) (2026-12-05)

### Features

- decode Biobase ExpressionSet workspaces ([`eb02fc1`](https://github.com/jolars/datamonger/commit/eb02fc1e5a03c78100d5303bde0822e17faf8f3d))
- decode GEO tables in the shared core ([`75e2c48`](https://github.com/jolars/datamonger/commit/75e2c487f7e3dcf5ef97edae4cda4e1ba5d29472))
- decode HDF5 arrays in the shared core ([`f21fceb`](https://github.com/jolars/datamonger/commit/f21fceb7fbc249d4e556cf5bf661dc2727a531f7))
- decode hyperedge lists in the shared core ([`ffd643d`](https://github.com/jolars/datamonger/commit/ffd643d2aa5cca35af21e5b6ed7fb5db05d24b88))
- decode NumPy arrays in the shared core ([`731daec`](https://github.com/jolars/datamonger/commit/731daecc22c128744f9bd8c2f9d5023589238ac9))
- decode literal-tab text in the shared core ([`04a4c88`](https://github.com/jolars/datamonger/commit/04a4c88bd56d6bd5e5c9966cab56bd58145a83c4))
- decode the original Sector layout in LIBSVM v3 ([`0111a09`](https://github.com/jolars/datamonger/commit/0111a09143c0edd7006995015627dca727479aa1))
- decode LIBSVM version 3 ([`1fa70f4`](https://github.com/jolars/datamonger/commit/1fa70f4948dbe31353529f00b28c1f1ab63142f5))
- stream named TAR members in the Rust core ([`7b6069e`](https://github.com/jolars/datamonger/commit/7b6069e383063df3b7097c4a672868abb2f5ab8a))
- stream XZ artifacts in the Rust core ([`56fd9de`](https://github.com/jolars/datamonger/commit/56fd9ded59a11ca4717f947ed16dfe8d6d5befcc))
- decode Parquet tables in the Rust core ([`5356e1a`](https://github.com/jolars/datamonger/commit/5356e1acc9e6a7c621fc8335540f974c7e2678b4))
- decode XLSX workbooks in the Rust core ([`26f5fa7`](https://github.com/jolars/datamonger/commit/26f5fa7e3e45eafa7ffa5225de0d78d01f571ede))
- decode named objects from R workspaces ([`fbd69ca`](https://github.com/jolars/datamonger/commit/fbd69cac0527e8c1922d7733bb078fea29de4472))
- decode RDS in the Rust core ([`090f621`](https://github.com/jolars/datamonger/commit/090f621a0236f136df865d2b79e3ffc7769a9b18))

### Bug Fixes

- name the AHORN decoder for its format ([`365743c`](https://github.com/jolars/datamonger/commit/365743c704174eb1381386275bb3b0078aa58e5d))

## [0.6.0](https://github.com/jolars/datamonger/compare/datamonger-core-v0.5.0...datamonger-core-v0.6.0) (2026-11-30)

### Features

- stream named ZIP artifact members ([`c05da8b`](https://github.com/jolars/datamonger/commit/c05da8bda0e0dc5b40eb2c86e9990dab52d0622b))
- support cancellation with delimited layouts ([`ebd63da`](https://github.com/jolars/datamonger/commit/ebd63da63c4a0b3fa8c49f57507dd02300801800))

### Bug Fixes

- replace vulnerable ZIP and benchmark dependencies ([`c1f8c81`](https://github.com/jolars/datamonger/commit/c1f8c8114b46d77d0581364b6d5de9d6d8c3ecf4))

## [0.5.0](https://github.com/jolars/datamonger/compare/datamonger-core-v0.4.0...datamonger-core-v0.5.0) (2026-11-27)

### Features

- decode sparse label joins ([`21c23d2`](https://github.com/jolars/datamonger/commit/21c23d2de621e4d2d99a82e5f46feb1dfff67502))

## [0.4.0](https://github.com/jolars/datamonger/compare/datamonger-core-v0.3.0...datamonger-core-v0.4.0) (2026-11-20)

### Features

- add graph and hypergraph decoding to Rust core ([`d716ad9`](https://github.com/jolars/datamonger/commit/d716ad95c3f13f7860155db5475da3c8560d1f90))
- support delimited text preambles and headerless input ([`82e4089`](https://github.com/jolars/datamonger/commit/82e4089349930ca4f35ffadde9222676429e1081))

## [0.3.0](https://github.com/jolars/datamonger/compare/datamonger-core-v0.2.0...datamonger-core-v0.3.0) (2026-11-19)

### Features

- decode semicolon-delimited CSV ([`cbb63e0`](https://github.com/jolars/datamonger/commit/cbb63e055a1c36317ce0bcea585bb492ab545fba))

### Performance Improvements

- speed up CSV decoding and benchmark against `csv` ([`9a6ec62`](https://github.com/jolars/datamonger/commit/9a6ec623d2eb9cd83acffb6a9204f07b83377347))
- borrow delimited fields from the input record ([`7407312`](https://github.com/jolars/datamonger/commit/7407312acef88885410d9d499e5adca7c100d847))
- parse LIBSVM feature indices in one pass ([`aca4879`](https://github.com/jolars/datamonger/commit/aca48794e41094e837b20726db79bbf2d7ff8e8e))
- scan LIBSVM delimiters as bytes ([`75d5952`](https://github.com/jolars/datamonger/commit/75d59524f161f94f2f91134265ffdca6d80e412e))

## [0.2.0](https://github.com/jolars/datamonger/compare/datamonger-core-v0.1.0...datamonger-core-v0.2.0) (2026-10-27)

### Features
- **registry:** add Madelon with LIBSVM decoder v2 ([`9b07dd2`](https://github.com/jolars/datamonger/commit/9b07dd2196037442ea0bbd88ef2c3bed7dc212da))
- support named dataset splits ([`72dbdf9`](https://github.com/jolars/datamonger/commit/72dbdf9f489934218867f5c69d665448363d853e))
- migrate Julia decoding to native core (#19) ([`3b7b4c0`](https://github.com/jolars/datamonger/commit/3b7b4c00ba8b785c5e887fa34385c7775d5836ff))
- **python:** use the native decoding core ([`6985816`](https://github.com/jolars/datamonger/commit/6985816163d93eac2a0246d1d086226e132c052d))
- **registry:** record preprocessing metadata ([`c10b300`](https://github.com/jolars/datamonger/commit/c10b30057163e9e062e8a78ba534d19f161d1896))
- add Rust core and migrate R backend ([`510c863`](https://github.com/jolars/datamonger/commit/510c8631bd8c063454d933d3998fe8f878a02dc1))
