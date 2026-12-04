# Datamonger format reference

- [Registry and retrieval](registry.md) covers dataset identity, index
  generation, artifact verification, caching, and errors.
- [Decoders](decoders.md) defines how artifact bytes become logical datasets.
- Canonical form [1](canonical-form.md) and [2](canonical-form-v2.md) define
  the bytes used for decoded verification.
- [JSON Schemas](schema/) define versioned authoring and generated records.
- [Conformance fixtures](../tests/conformance/) exercise the shared behavior.

See the [registry guide](../registry/README.md) for authoring and releasing
datasets. The [spec-v1
tag](https://github.com/jolars/datamonger/tree/spec-v1/spec) preserves the
original specification and its release history.
