# Changelog

## [0.3.0](https://github.com/jolars/datamonger/compare/datamonger-julia-v0.2.0...datamonger-julia-v0.3.0) (2026-12-24)

### Features

- bundle registry 1.15.0 (#151) ([`85b1a89`](https://github.com/jolars/datamonger/commit/85b1a89586199025d9c19517ca715cf805eecd42))
- support bundled artifacts in Julia ([`c1eab4c`](https://github.com/jolars/datamonger/commit/c1eab4c134ed30fac90a3a5dbc566038be1c66b8))
- bundle registry 1.14.0 (#143) ([`876bfc1`](https://github.com/jolars/datamonger/commit/876bfc1f135ac41274c09554618e34ebf6eaa2bd))
- decode sparse row splits in Julia ([`85582d3`](https://github.com/jolars/datamonger/commit/85582d3a5dbff26cfc871766857c374f49f769c8))
- fetch dense text splits in Julia ([`a999b3e`](https://github.com/jolars/datamonger/commit/a999b3e6ae8ec65a4645749c3685da22d02d66e8))
- accept registry schema 15 in Julia ([`94b4476`](https://github.com/jolars/datamonger/commit/94b44768b332d82d24e0507d563856ef3fd8f11f))
- fetch sparse ARFF datasets in Julia ([`495f356`](https://github.com/jolars/datamonger/commit/495f356bdc73972357636760bff552b6e0ce2d56))
- read portable artifact stores in Julia ([`34a1c3c`](https://github.com/jolars/datamonger/commit/34a1c3c80023c92a9b585d41df50df058f631118))

### Bug Fixes

- **julia:** identify download requests as Datamonger ([`3faa96d`](https://github.com/jolars/datamonger/commit/3faa96d16810e5bb93a19c2a9a63b0d16fab3b5f))

## [0.2.0](https://github.com/jolars/datamonger/compare/datamonger-julia-v0.1.0...datamonger-julia-v0.2.0) (2026-12-07)

### Features

- bundle registry 1.12.0 (#108) ([`48cd0d9`](https://github.com/jolars/datamonger/commit/48cd0d997027961ecb3830efef3ea0cba43ffe68))
- bundle registry 1.11.0 (#105) ([`515c9d6`](https://github.com/jolars/datamonger/commit/515c9d64a5f4e96a18276695e55fa61d669e74ae))
- fetch GEO tables in Julia ([`46bbba0`](https://github.com/jolars/datamonger/commit/46bbba0a7d46116a050bce8798bf862edc010cb1))
- fetch HDF5 arrays in Julia ([`ff965e1`](https://github.com/jolars/datamonger/commit/ff965e19a9e2b2d2fae6723902fdb8836618a390))
- fetch hyperedge lists in Julia ([`1e8c95c`](https://github.com/jolars/datamonger/commit/1e8c95ca064c8f3fc31ccf44ccb4177b3cbec641))
- fetch NumPy arrays in Julia ([`3db0c74`](https://github.com/jolars/datamonger/commit/3db0c7462470ae6e62c92063982d9f68fc43de22))
- decode literal-tab tables in Julia ([`318bc45`](https://github.com/jolars/datamonger/commit/318bc452d47829a4a0200309aa4072a192d3ea8e))
- decode the LIBSVM v3 Sector layout in Julia ([`e40ba93`](https://github.com/jolars/datamonger/commit/e40ba93a87a8676cb17018907eb83e752e2c5098))
- decode LIBSVM version 3 in Julia ([`5383b00`](https://github.com/jolars/datamonger/commit/5383b00e7aea3b653ff3f4be36f809f99d2ae5c2))
- decode named TAR members in Julia ([`17f1251`](https://github.com/jolars/datamonger/commit/17f1251392b8ff30bf788e5774bc3cd6812f2518))
- decode XZ artifacts in Julia ([`e36a4b6`](https://github.com/jolars/datamonger/commit/e36a4b63b4cc3f5e767eb91fd0d13e031e2015a0))
- fetch Parquet datasets in Julia ([`83df745`](https://github.com/jolars/datamonger/commit/83df7450e8d9ce82fd98cc85a4a56bcb62743c4f))
- fetch XLSX datasets in Julia ([`4988b92`](https://github.com/jolars/datamonger/commit/4988b9211d7054b2518add6a0c73d010567b7763))
- fetch R workspace datasets in Julia ([`975f203`](https://github.com/jolars/datamonger/commit/975f203f6d1cdd60fa409a6e85717bb908f83a5a))
- fetch RDS datasets in Julia ([`429cbed`](https://github.com/jolars/datamonger/commit/429cbedb74e6625fc6fe00ec679bb2c838c33192))
- allow curated dataset shorthand in Julia ([`68b3ced`](https://github.com/jolars/datamonger/commit/68b3ced64445af16fb18a14ee506144fce49613c))
- bundle registry 1.10.0 (#95) ([`e2b2983`](https://github.com/jolars/datamonger/commit/e2b29835425090201bf737e6f544a2be4c84bfac))
- bundle registry 1.9.0 (#93) ([`9545f4c`](https://github.com/jolars/datamonger/commit/9545f4cfac9d0612e9316fde68e96f04c360526d))
- decode named row-range splits in Julia ([`99de7e9`](https://github.com/jolars/datamonger/commit/99de7e9c45cd86d2dc1824ab7de0288e69f90bae))
- decode ZIP artifact members in Julia ([`7c0e13b`](https://github.com/jolars/datamonger/commit/7c0e13b7d2282dbf8a99c66b36a9cdcdb28c1f46))
- fetch headerless delimited tables in Julia ([`9aee6e0`](https://github.com/jolars/datamonger/commit/9aee6e0fed89b69dfb1f8e723c24c40d8aba5000))
- fetch sparse label joins in Julia ([`7965c1b`](https://github.com/jolars/datamonger/commit/7965c1be4e72f37bf058fe1656b48fae4d374a2f))

### Bug Fixes

- **julia:** require `Datamonger_jll` 0.7 ([`242209d`](https://github.com/jolars/datamonger/commit/242209d5d05fecbfd5decbdfeff0d0dec3a3fe64))
- name the AHORN decoder for its format ([`365743c`](https://github.com/jolars/datamonger/commit/365743c704174eb1381386275bb3b0078aa58e5d))

## [0.1.0](https://github.com/jolars/datamonger/compare/datamonger-julia-v0.0.0...datamonger-julia-v0.1.0) (2026-11-02)

### Features

- bundle registry 1.4.0 (#27) ([`cbce1ad`](https://github.com/jolars/datamonger/commit/cbce1ade915e61aede10d65d8d0fa16169e94a11))
- **registry:** add Madelon with LIBSVM decoder v2 ([`9b07dd2`](https://github.com/jolars/datamonger/commit/9b07dd2196037442ea0bbd88ef2c3bed7dc212da))
- bundle registry 1.3.0 (#22) ([`ea697d3`](https://github.com/jolars/datamonger/commit/ea697d377befc316983d3294bb7880de95ace527))
- support named dataset splits ([`72dbdf9`](https://github.com/jolars/datamonger/commit/72dbdf9f489934218867f5c69d665448363d853e))
- migrate Julia decoding to native core (#19) ([`3b7b4c0`](https://github.com/jolars/datamonger/commit/3b7b4c00ba8b785c5e887fa34385c7775d5836ff))
- **registry:** record preprocessing metadata ([`c10b300`](https://github.com/jolars/datamonger/commit/c10b30057163e9e062e8a78ba534d19f161d1896))
- add dataset citations and `cite_data()` ([`33c2805`](https://github.com/jolars/datamonger/commit/33c280542886c1a4d1c8a14dc7664b647d96e138))
- bundle registry 1.2.0 (#17) ([`bebb89d`](https://github.com/jolars/datamonger/commit/bebb89d6f2f43b4d4f58d1e54574b268d8fd633e))
- bundle stable registry in all clients ([`1ea6a3e`](https://github.com/jolars/datamonger/commit/1ea6a3e122c617b32515ced7f1f6aa65cfca5421))
- support qualified dataset references ([`3e9fbce`](https://github.com/jolars/datamonger/commit/3e9fbcec1ed403e32a35cf68758555421c702c19))
- default to use cache ([`5d2ae74`](https://github.com/jolars/datamonger/commit/5d2ae74d735ae3abb974ff720cd2269a4606c224))
- add Julia client ([`d774083`](https://github.com/jolars/datamonger/commit/d77408309cc2db12f80ccac6f826a94817c35c07))

### Bug Fixes

- **julia:** pin published native artifacts ([`e4f18a2`](https://github.com/jolars/datamonger/commit/e4f18a29544ff28c43c0e294e45f76ec8191c0fb)), ref [#4](https://github.com/jolars/datamonger/issues/4)
- **julia:** reuse leases for repeated artifacts ([`94aad87`](https://github.com/jolars/datamonger/commit/94aad87b5747af1813a1673050ec863ca6f1aa04))
- prepare clients for documentation builds ([`5e8dd6c`](https://github.com/jolars/datamonger/commit/5e8dd6c4f816dbacb3406e69655830d061d6469c))
