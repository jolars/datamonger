# Changelog

## [0.9.0](https://github.com/jolars/datamonger/compare/datamonger-ffi-v0.8.0...datamonger-ffi-v0.9.0) (2026-12-12)

### Features

- expose dense text splits through the C ABI ([`5614473`](https://github.com/jolars/datamonger/commit/5614473f6584bfebc31c60ec1263bdf310a1c2c2))

### Dependencies

- updated crates/datamonger-core to v0.9.0

## [0.8.0](https://github.com/jolars/datamonger/compare/datamonger-ffi-v0.7.0...datamonger-ffi-v0.8.0) (2026-12-11)

### Features

- expose sparse ARFF through the C ABI ([`aa64278`](https://github.com/jolars/datamonger/commit/aa642782422edeff5b7be64c74aac78926e32660))

### Dependencies

- updated crates/datamonger-core to v0.8.0

## [0.7.0](https://github.com/jolars/datamonger/compare/datamonger-ffi-v0.6.0...datamonger-ffi-v0.7.0) (2026-12-05)

### Features

- expose GEO table decoding through the C ABI ([`5af08b9`](https://github.com/jolars/datamonger/commit/5af08b96e8ba4cf3c1bba58c476ecd7acfc2ef8e))
- expose HDF5 decoding through the C ABI ([`9f16b6a`](https://github.com/jolars/datamonger/commit/9f16b6a62bc23eb811016c7b1ad105637604f727))
- expose hyperedge list decoding through the C ABI ([`41d11ad`](https://github.com/jolars/datamonger/commit/41d11ad26ef9b570be12bad515a9c8dcacb810c8))
- expose NumPy arrays through the C ABI ([`bef6534`](https://github.com/jolars/datamonger/commit/bef653404a3e15fd808834325c5ef9bbdf379689))
- expose delimited-text v4 through the C ABI ([`dd30133`](https://github.com/jolars/datamonger/commit/dd3013340025d02b3914fd1ef02e1a4fe5d3380a))
- expose the Sector layout through the C ABI ([`17487fe`](https://github.com/jolars/datamonger/commit/17487fe70d66cc7099e1d3e62680c826d2f08690))
- expose LIBSVM version 3 through the C ABI ([`a1fe4b4`](https://github.com/jolars/datamonger/commit/a1fe4b4d4ecdccca318acb35c71af102384dce54))
- expose named TAR members through the C ABI ([`4448148`](https://github.com/jolars/datamonger/commit/4448148c2bc3b46992c7db2e0a1ab68f547b350a))
- expose XZ artifact compression through the C ABI ([`38d19bc`](https://github.com/jolars/datamonger/commit/38d19bc81136710f8c4d2b9acb1f19f880abe4c1))
- expose the Parquet decoder through the C ABI ([`a7e293b`](https://github.com/jolars/datamonger/commit/a7e293b6f6cc1fd6551f3a0423307ee8cbabc0d2))
- expose the XLSX decoder through the C ABI ([`692107b`](https://github.com/jolars/datamonger/commit/692107b13ff42ee1073edded301a2e43ee6c4295))
- expose the R workspace decoder through the C ABI ([`c65b13d`](https://github.com/jolars/datamonger/commit/c65b13ddabfb8a755df3c3b2873c7829eee0c760))
- expose the RDS decoder through the C ABI ([`89ef376`](https://github.com/jolars/datamonger/commit/89ef376d2cdfc5585944958b8fa7398508ea096f))

### Bug Fixes

- name the AHORN decoder for its format ([`365743c`](https://github.com/jolars/datamonger/commit/365743c704174eb1381386275bb3b0078aa58e5d))

### Dependencies

- updated crates/datamonger-core to v0.7.0

## [0.6.0](https://github.com/jolars/datamonger/compare/datamonger-ffi-v0.5.0...datamonger-ffi-v0.6.0) (2026-11-30)

### Features

- support ZIP artifact members in the C ABI ([`af5d0e6`](https://github.com/jolars/datamonger/commit/af5d0e6b1da0aeaea29e6edde2824b78e05517f2))
- expose delimited layouts through the C ABI ([`0553b1f`](https://github.com/jolars/datamonger/commit/0553b1f59805690243c4329bca8222c3e2ebbf1e))

### Dependencies

- updated crates/datamonger-core to v0.6.0

## [0.5.0](https://github.com/jolars/datamonger/compare/datamonger-ffi-v0.4.0...datamonger-ffi-v0.5.0) (2026-11-27)

### Features

- expose sparse label joins through the C ABI ([`e1b37e1`](https://github.com/jolars/datamonger/commit/e1b37e12e33f5640e8b1b6a34a0ed9766c3c9326))

### Dependencies

- updated crates/datamonger-core to v0.5.0

## [0.4.0](https://github.com/jolars/datamonger/compare/datamonger-ffi-v0.3.1...datamonger-ffi-v0.4.0) (2026-11-22)

### Features

- expose graph decoding through the C ABI ([`4ab15f4`](https://github.com/jolars/datamonger/commit/4ab15f4c642b26addc17a005f85ffcded6b8e870))

## [0.3.1](https://github.com/jolars/datamonger/compare/datamonger-ffi-v0.3.0...datamonger-ffi-v0.3.1) (2026-11-20)

### Dependencies

- updated crates/datamonger-core to v0.4.0

## [0.3.0](https://github.com/jolars/datamonger/compare/datamonger-ffi-v0.2.0...datamonger-ffi-v0.3.0) (2026-11-19)

### Features

- expose semicolon decoding through the C ABI ([`ac53b16`](https://github.com/jolars/datamonger/commit/ac53b16f81a11745a5a59396b474fdaf769342f8))

### Dependencies

- updated crates/datamonger-core to v0.3.0

## [0.2.0](https://github.com/jolars/datamonger/compare/datamonger-ffi-v0.1.0...datamonger-ffi-v0.2.0) (2026-10-27)

### Features
- **registry:** add Madelon with LIBSVM decoder v2 ([`9b07dd2`](https://github.com/jolars/datamonger/commit/9b07dd2196037442ea0bbd88ef2c3bed7dc212da))
- migrate Julia decoding to native core (#19) ([`3b7b4c0`](https://github.com/jolars/datamonger/commit/3b7b4c00ba8b785c5e887fa34385c7775d5836ff))

### Dependencies
- updated crates/datamonger-core to v0.2.0
