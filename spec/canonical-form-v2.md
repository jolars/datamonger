# Canonical Logical Form Version 2

Canonical form 2 uses the framing and encoding rules of [version
1](canonical-form.md), with the stream header version set to `2` and the
following additions.

- Component kind `4` is a dense array of rank 3 through 64. After the rank byte,
  write each axis extent as a `uint64` in axis order. The element count is the
  mathematical product of the extents and must fit `uint64`. A zero extent
  produces an empty validity bitmap and value sequence.
- Element type `5` is `uint8`, valid for vectors, dense matrices, and dense
  arrays. Each value occupies one byte. Invalid elements use a zero byte.

Dense arrays follow the same validity bitmap and value rules as dense matrices.
Elements follow row-major logical order, with the last axis varying fastest.
The dimension order is independent of the host's storage order.

NumPy and HDF5 decoder version 1 use canonical form 2 for all their outputs,
including datasets composed solely of vectors or matrices. Verification records
follow the version 1 lifecycle.
