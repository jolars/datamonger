# Datamonger conformance corpus

This directory is the language-neutral conformance descriptor schema version 1.
Paths in `cases.json` are relative to this directory. Every listed case is
required for a specification revision 1 implementation claim.

Each decoder case names its `decoder` and `decoder_version`, supplies the
complete recipe, and gives the expected digest under the document's
`canonical_form`. A single-artifact case names one input path; an assembly case
maps each specified input role to its path. `canonical/cases.json` names its
`canonical_form` and supplies logical values and exact canonical bytes as
lowercase hexadecimal, avoiding a language-specific fixture serializer.
`fuzz-regressions.json` stores minimized byte inputs with an explicit decoder
version and required failure stage. `malformed.json` also names its decoder and
error-taxonomy versions, while `errors.json` names the shared
`error_taxonomy_version` and enumerates its categories.

Each decoder case names its immutable test-registry dataset so clients can
exercise the same golden through their public registry API. Implementations may
use different native containers, exception types, and messages, but must agree
on logical values, canonical bytes, success or failure, and semantic failure
categories.

`preprocessing.json` exercises the manifest version 3 metadata extension,
including older manifests with no history, explicit unknown and absent
processing, ordered steps and parameters, and malformed records. Each case
declares its manifest schema version and expected validity. Implementations
must preserve valid metadata without changing decoded values or verification.

`named-splits.json` exercises the `named-splits` version 1 extension and manifest
schema version 4. It includes complete manifests, artifact paths, expected
native values, independent canonical-form 1 golden bytes, and invalid recipes.
Clients must preserve declared split order, names, membership, and absent test
labels, including empty tables and names containing Unicode and path punctuation.
These cases extend the corpus without changing the revision 1 implementation
claim. Golden bytes were produced by the independent Python decoder and
canonical encoder in `packages/python/tests/reference`, with names qualified
according to the named splits section in `spec/decoders.md`.

`xz-artifact.json` wraps the small LIBSVM fixture in XZ and retains its
canonical digest.

`tar-members.json` wraps the same LIBSVM fixture in three small GNU TAR
archives modeled on the two Criteo releases and the per-day URL release.
The `criteo-tb.tar.xz` fixture encodes the selected member size in GNU base-256.

`libsvm-v2.json` adds explicit positive, negative, and underflowed zeros to the
small LIBSVM fixture. All four decoders must reproduce the existing fixture's
canonical-form 1 digest after omitting these entries. Decoder v1 continues to
reject this input. The version 1 fixture and its digest remain unchanged.

`libsvm-v3.json` expresses the same sparse values with spaces and tabs after
the feature colon and decimals with a leading or trailing dot. Its digest
matches the version 1 fixture.

`libsvm-sector.json` exercises the original Sector layout with zero-based feature
pairs, distinct metadata and labels, and a row without features. The split
digest covers a second input with different metadata and features.

`libsvm-multilabel.json` describes a schema 6 dataset with train and test
splits, unordered labels, empty label sets, and a class absent from both
splits. The expected bytes encode the two pairs of hand-specified sparse
matrices under canonical form 1.

`graphs.json` exercises schema 8 graph tables and HIF and the schema 13
AHORN decoder. The AHORN fixture includes an isolate, an inferred
node, and two hyperedges with identical members. The goldens encode
hand-specified topology columns.

`sparse-label-join.json` exercises schema 9 with two ordered training shards
and one test shard. Its expected digest covers the sparse values, document
IDs, and lexicographically ordered label codes and was checked with the
independent Python canonical encoder.

`headerless-delimited.json` exercises delimited text version 3 through a
schema 10 registry. Its semicolon-delimited artifact has two preamble lines
and no header. It decodes to the same typed columns and canonical digest as
`mixed.csv`.

`literal-tabs.json` exercises delimited text version 4 through a schema 13
registry. The headerless artifact follows the documented EURLEX57K layout.
Its digest covers document IDs, the serialized label fields, and text with
literal quotes.

`rds.json` exercises schema 13 and RDS decoder version 1. The synthetic
R-generated artifacts cover XDR serialization versions 2 and 3, native
tables, nested member selection, both matrix axes, and missing values.
The golden digests use the independent Python canonical encoder.

`rdata.json` exercises schema 13 and workspace decoder version 1. The
artifacts were generated with R `save()` using the table and arrays from
the corresponding RDS fixtures, with a named list before the selected
object and an integer after it. Their canonical digests match the RDS
goldens.

`xlsx.json` exercises a named sheet, the 1904 calendar, source row
positions, blank cells, rich text, explicit empty strings, and cached
formula values. Its digest uses the independent Python canonical encoder.

`parquet.json` exercises a flat table written with PyArrow. The file uses
multiple row groups, nullable and required columns, and several page codecs. The
expected values distinguish nulls, NaN, and empty strings, and represent 64-bit
integers as decimal strings. The core also checks the zero-row file
`artifacts/parquet-empty.parquet`.

`npy.json` exercises paired images and ordered video frames through schema 13.
The fixtures include C- and Fortran-order payloads, big-endian frame and pair
IDs, and a boolean evaluation mask. Each case records independently framed
canonical form 2 bytes and their SHA-256 digest.

`hdf5.json` selects arrays from a standalone HDF5 file written by h5py. It
covers compact, contiguous, and chunked data, deflate with shuffle and
Fletcher32, big-endian numeric types, empty axes, exact large integers, and
boolean enums. It records independently framed canonical form 2 bytes.

`geo-table.json` exercises both GEO table layouts, including quoted Series
Matrix fields, missing values, and literal quotes in platform annotations.

`sparse-arff.json` exercises schema 14 with a numeric target between two
predictors. The artifact includes omitted values, explicit zeros, and quoted
attribute names. Its canonical digest agrees with the equivalent LIBSVM data.

`task-feature-columns.json` exercises schema 15 with a task that selects
columns 4 and 2, in that order, from the small LIBSVM matrix. The dataset still
returns and verifies all four columns.
