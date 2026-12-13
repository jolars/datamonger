# Decoders

A representation selects a recipe with `decoder` and `decoder_version`. The
[manifest schemas](schema/) define which recipes are available in each schema
version. The [conformance fixtures](../tests/conformance/) exercise parsing and
logical output across clients.

## Delimited text version 1

`delimited-text` version 1 handles CSV and TSV artifacts. Every listed option is
required except `missing_values`, whose default is an empty array. Unknown
options are errors.

### Recipe

- `encoding` is `utf-8`; a byte-order mark is invalid.
- `delimiter` is `,` for a `csv` artifact or one horizontal tab for `tsv`.
- `header` is `true`.
- `quote` is `"` and `escape` is `double`.
- `row_order` is `source`.
- `columns` is a nonempty ordered array of unique, nonempty names and one of
  `float64`, `int64`, `string`, or `bool`.
- `missing_values` is an array of unique strings matched exactly after CSV
  unquoting and before lexical conversion.

The representation has exactly one input named `data`. The input artifact format
and delimiter must agree. Components are ordered exactly as `columns`.

### Record grammar

Records end with LF or CRLF; bare CR is invalid. The final record terminator may
be omitted. Every physical line is one record, including a blank line, which
contains one empty field. Line breaks inside quoted fields are invalid.

A field is quoted or unquoted. An unquoted field extends to the delimiter or
record end and may not contain `"`. A quoted field is enclosed in `"`; an
interior quote is escaped as `""`; the closing quote must be followed
immediately by a delimiter or record end. Fields are never trimmed.

The first record must equal the declared column names exactly. Every following
record must have exactly the declared field count. A header-only artifact
produces zero-length components; an empty artifact is invalid.

### Lexical conversion

- `int64` accepts `-?(0|[1-9][0-9]*)` in the signed 64-bit range.
- `float64` accepts `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?`. The
  mathematical value is rounded to binary64 using round-to-nearest,
  ties-to-even. Overflow and a non-finite result are invalid; underflow and
  signed zero are permitted.
- `bool` accepts only `true` and `false`.
- `string` preserves the decoded Unicode scalar sequence exactly.

Missing tokens bypass conversion and produce invalid logical values with the
canonical zero storage for their type. The decoder validates declared component
names, types, and lengths before exposing a native table.

## Delimited text version 2

Manifest schema 5 adds `delimited-text` version 2, including as a child of
`named-splits` version `1`.

Version 2 follows [version 1](#delimited-text-version-1) and accepts either a
comma (`,`) or a semicolon (`;`) for an artifact with `format: csv`. An artifact
with `format: tsv` requires a horizontal tab. The manifest explicitly declares
the delimiter. The same quoting, escaping, and canonical verification rules
apply with each delimiter.

## Delimited text version 3

Manifest schema 10 adds `delimited-text` version 3 for standalone tables and
children of `named-splits` version 1. Version 3 follows [version
2](#delimited-text-version-2) with two layout options.

- `skip_lines` is an optional integer from 0 through 4294967295 and defaults to 0.
  Discard exactly this many leading physical lines before parsing the table. The
  discarded lines must follow the encoding and line-ending rules but may contain
  arbitrary text. Reaching the end of input before discarding the declared
  number of lines is an error.
- `header` is a required boolean. If true, the first remaining record must match
  the declared column names. If false, every remaining record is a data row. The
  decoder assigns the names and types from `columns` by position and emits
  components in that order. A headerless input with no remaining records
  produces zero-length components.

For SNAP road networks such as `roadNet-CA`, use `skip_lines: 4` and
`header: false` with two integer columns. The decoder retains source row order,
including rows with reversed endpoint pairs.

## Delimited text version 4

Manifest schema 13 adds literal-tab tables for standalone `delimited-text`
representations and for both versions of `named-splits`. Use `format: tsv`,
`delimiter: "\t"`, `quote: null`, and `escape: none`. All other options follow
[version 3](#delimited-text-version-3).

Every tab separates fields. A double quote is an ordinary character anywhere in
a field, including at the beginning or end. Consecutive quotes, backslashes, and
spaces are preserved, and missing tokens match the literal field. The line
ending, UTF-8, field count, and lexical conversion rules still apply. If
`header` is true, the literal header fields must match the declared names.

The LIBSVM catalog's Hyperpartisan and IMDb sentiment records have a label
followed by text and use `header: false`. The raw KDD2010 bridge tables have a
header. For the catalog's EURLEX57K records, declare three string columns for
the document ID, serialized label list, and text. The label-list field retains
its source spelling and order, including an empty field if present.

## LIBSVM and SVMLight version 1

This document is normative for the strict common LIBSVM/SVMLight subset decoded
by `libsvm` version `1`. Unknown or omitted options are errors.

### Recipe

- `index_base` is `1`.
- `feature_count` is a positive integer no greater than `2^53 - 1`.
- `duplicate_features` is `error`.
- `label_type` is `int64` or `float64`.
- `row_order` is `source`.
- `target_name` is nonempty and distinct from `features`.

The single-artifact representation has one input named `data`. It produces a
`float64` CSR matrix named `features`, followed by a fully valid vector with the
declared target name and label type. Omitted features are structural zeros.

The `libsvm-split` version `1` assembly applies the same parser independently to
inputs `train` and `test`, in that order. It produces `train_features`,
`train_<target_name>`, `test_features`, and `test_<target_name>` in that order;
it never concatenates or discards a split.

### Record grammar

The artifact is UTF-8 without a byte-order mark. Records use LF or CRLF, and the
final terminator may be omitted. An empty artifact produces zero rows. Blank
records and leading ASCII whitespace are invalid. Fields are separated by one or
more ASCII spaces or tabs; trailing separators are allowed. Unicode whitespace,
comments, and SVMLight `qid` fields are unsupported.

Each record contains a label followed by zero or more `index:value` fields.
Indices use `(0|[1-9][0-9]*)`, fall within `1..feature_count`, and strictly
increase. Duplicate and out-of-order indices are errors.

`int64` labels use `[+-]?(0|[1-9][0-9]*)` within the signed 64-bit range. Float
labels and feature values use
`[+-]?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?`, rounded to binary64 using
round-to-nearest, ties-to-even. Overflow and non-finite results are invalid.
Feature values that round to positive or negative zero are invalid because
canonical-form version 1 forbids stored sparse zeros.

## LIBSVM and SVMLight version 2

Manifest schema 5 adds `libsvm` and `libsvm-split` version 2.

Version 2 follows [version 1](#libsvm-and-svmlight-version-1) with one change to
zero-valued feature entries. After parsing and rounding a feature value to
binary64, the decoder omits the entry if its value is positive or negative zero.
This includes nonzero decimal values that underflow to zero. Labels are never
omitted.

All input indices, including those belonging to omitted zero entries, must
remain in range and strictly increasing. Duplicate and out-of-order indices
remain errors. The declared feature count, row count, row order, labels, and
train/test boundaries are preserved, including rows containing only zeros. All
other grammar, recipe options, component names, and types match version 1.

Both splits in `libsvm-split` version 2 use the version 2 parser. A
`named-splits` version 1 assembly in schema 5 may select `libsvm` version 2 for
any child independently; the assembly itself remains version 1.

Canonical-form version 1 is unchanged: decoded sparse matrices store no zeros.
An explicit zero and an omitted feature therefore produce identical canonical
bytes. Artifact size and SHA-256 still cover the exact upstream bytes, including
explicit zeros. Omitting zeros is decoder normalization, not a rewrite of the
downloaded artifact or statistical preprocessing.

## LIBSVM and SVMLight version 3

Manifest schema 13 adds `libsvm` and `libsvm-split` version 3. A `named-splits`
version 1 assembly can select `libsvm` version 3 for each child independently.

Version 3 extends the version 2 record grammar. Zero or more ASCII spaces or
tabs may appear immediately after the colon in a feature field, such as
`177: .18`. The colon must still immediately follow the index, and the value
must appear on the same line.

Float labels and feature values may omit the digits on either side of the
decimal point if digits remain on the other side. Examples include `.7`,
`3504.`, and `-.5e+2`. The full grammar is
`[+-]?((0|[1-9][0-9]*)(\.[0-9]*)?|\.[0-9]+)([eE][+-]?[0-9]+)?`. All other
version 2 rules apply, including index validation, integer label syntax, and
omission of feature values that round to zero.

### Original Sector layout

Set `layout: sector` in a version 3 recipe to decode the original Sector files.
Omit `layout` for standard LIBSVM and SVMLight records. A `named-splits` version
1 assembly can set the layout for each child independently.

Each record contains a signed `int64` metadata field, the label, and zero or
more feature index and value pairs. One or more ASCII spaces or tabs separate
all fields, including each index from its value. For example, `7 2 0 1.5 3 2`
has metadata 7, label 2, and features at indices 0 and 3. Set `index_base` to 0.
Indices must be strictly increasing and less than `feature_count`. Metadata
follows the integer label grammar. All other encoding, numeric, and sparse zero
rules follow version 3.

The decoder appends a fully valid `int64` vector named `metadata` after the
response. The `target_name` must differ from `features` and `metadata`. The
split decoder prefixes all three components from each input with `train_` or
`test_`. Clients expose the metadata alongside each sparse dataset's features
and response.

## Sparse ARFF version 1

Manifest schema 14 supports `sparse-arff` version 1 for numeric supervised
datasets in [Weka's sparse ARFF format][weka-arff]. The sole input role is
`data`, with artifact format `sparse-arff`. The two required options are
`feature_count`, a positive integer no greater than 2^53 − 1, and `target_name`,
the exact name of the target attribute. The target name must be nonempty,
contain no NUL, and differ from `features`.

The header contains one `@relation`, one `@attribute` per column, and `@data`,
in that order. Directive and type keywords are case-insensitive. Attribute names
are unique and case-sensitive. Single or double quotes allow spaces and percent
signs in names. A backslash can escape a quote or backslash inside a quoted
name. The header must contain exactly `feature_count + 1` attributes, including
the target. All attributes use `numeric`, `real`, or `integer` and decode as
binary64.

The file is UTF-8 without a BOM and uses LF or CRLF. The final newline is
optional. Blank lines and percent-sign comments outside quoted header names are
ignored. A data row contains comma-separated `index value` pairs inside braces
on one line. Indices are zero-based, in range, and strictly increasing. Use
ASCII spaces or tabs between index and value. Numbers follow the [LIBSVM version
3 decimal grammar](#libsvm-and-svmlight-version-3). Dense rows, explicit missing
values (`?`), non-finite numbers, and instance weights are unsupported.

An omitted attribute has value zero, including an omitted target. The reader
omits both explicit and implicit feature zeros from storage. It removes the
target column from the feature matrix and keeps all other attributes in header
order. Output consists of a float64 CSR matrix named `features` followed by a
fully valid float64 vector named `target_name`. The decoder preserves data row
order and uses canonical form 1. Python, R, and Julia return their native sparse
dataset results.

[weka-arff]: https://waikato.github.io/weka-wiki/formats_and_processing/arff/

## Multilabel LIBSVM version 1

Manifest schema 6 allows `libsvm-multilabel` version 1 with one input named
`data`, including as a child of `named-splits` version 1. Use the LIBSVM v2
feature grammar and options, replacing `label_type` with `label_count` and
`label_index_base`. The count is between 1 and 2^53 - 1. The label base is 0 or
1 independently of the one-based feature indices.

A labeled row begins with an unsigned decimal ID or a comma-separated list of
IDs. The decimal grammar is `0|[1-9][0-9]*`. Every ID must be in the declared
range and appear at most once per row. The decoder sorts labels by column. A row
whose first non-whitespace field is a feature token has an empty label set. Only
feature-only rows may start with ASCII spaces or tabs. Blank records, empty
comma elements, and malformed features are decode errors. An empty artifact has
zero rows and retains both declared widths.

The decoder emits `features` followed by the declared target, using float64 CSR
for both. Label ID `k` corresponds to zero-based column `k - label_index_base`.
Assigned classes have a stored value of 1. Absent classes have structural zeros.
Row order and split membership follow the source. Canonical form 1 covers both
matrices.

Python and Julia return `MultilabelSparseDataset`. R returns a
`datamonger_multilabel_sparse_dataset`. Each exposes `features`, `response`, and
`label_index_base`. Julia and R use one-based native matrix indexing.

## SVMLight ranking version 1

Manifest schema 7 allows `svmlight-ranking` version 1 with one input named
`data`, including as a child of `named-splits` version 1. Use the LIBSVM v2
recipe, with `index_base` set to 0 or 1 and a target name distinct from
`features` and `query_id`.

Every data row contains a label, exactly one `qid:<id>` field, and zero or more
feature tokens. Query IDs use `0|[1-9][0-9]*` and fit in signed int64. The
decoder preserves IDs and source row order, including repeated and nonmonotone
IDs. Feature indices are strictly increasing and lie in the declared range from
`index_base` through `index_base + feature_count - 1`. LIBSVM v2 numeric grammar
and explicit zero normalization apply.

A hash starts a comment that extends to the end of the record. Comments after
data tokens and comment-only records are allowed. A comment-only record may
start with ASCII spaces or tabs. Other record rules follow LIBSVM v2.

The decoder emits the float64 CSR component `features`, the declared target
vector, and the fully valid int64 vector `query_id`, in that order. These
components use canonical form 1, including ordinary name qualification inside
named splits. Ranking tasks specify `features`, `target`, and `query_id` roles
for each participating split or for a single-artifact dataset.

Python and Julia expose a `RankingSparseDataset`. R exposes a
`datamonger_ranking_sparse_dataset`. Their fields are `features`, `response`,
and `query_id` in matching row order.

## Named splits version 1

### Recipe and inputs

`inputs` maps each provider split name to an artifact name. Split names are
nonempty UTF-8 strings, preserved exactly, including case, spaces, and
punctuation. Names must be unique. Do not rename validation data to test data.

`options` contains exactly `splits`, a nonempty ordered array. Each entry has
exactly `name`, `decoder`, `decoder_version`, and `options`. `name` selects the
same-named input. The input keys must equal the set of declared split names;
JSON object key order has no meaning. The array defines split and component
order. Multiple splits may explicitly select the same artifact.

Each child selects `delimited-text` version `1` or `libsvm` version `1` and
supplies that decoder's complete options. Nested assemblies are unsupported. The
artifact format, compression, accepted bytes, row order, logical types,
missingness, and errors follow the selected single-artifact contract. Clients
must dispatch child versions before interpreting their options. Invalid assembly
recipes or unsupported child versions fail as `unsupported-decoder`. Unknown
artifact references remain `unsupported-registry` errors.

Manifest schema version 5 also allows [delimited-text version
2](#delimited-text-version-2) as a child decoder. Manifest schema version 6 also
allows [multilabel LIBSVM version 1](#multilabel-libsvm-version-1). Manifest
schema version 7 also allows [SVMLight ranking version
1](#svmlight-ranking-version-1). Manifest schema version 10 also allows
[delimited-text version 3](#delimited-text-version-3). Manifest schema version
13 also allows [delimited-text version 4](#delimited-text-version-4), [LIBSVM
version 3](#libsvm-and-svmlight-version-3), and the [original Sector
layout](#original-sector-layout).

For example, the outline below assembles two labeled sparse inputs and a table
containing only test features. Replace each options placeholder with the
complete child recipe:

```yaml
decoder: named-splits
decoder_version: 1
inputs:
  train: training-artifact
  validation: validation-artifact
  test: test-features-artifact
options:
  splits:
    - name: train
      decoder: libsvm
      decoder_version: 1
      options: <training LIBSVM options>
    - name: validation
      decoder: libsvm
      decoder_version: 1
      options: <validation LIBSVM options>
    - name: test
      decoder: delimited-text
      decoder_version: 1
      options: <test feature column options>
```

### Logical output and verification

Decode each child independently. Preserve every row, its original order, and its
split membership. Do not concatenate, shuffle, rebalance, or discard rows. A
feature-only table has no response component. Do not invent labels, add a column
of missing labels, or require a target column to decode it. Version 1 LIBSVM
continues to require labels; use a delimited feature-only artifact when the
provider has no labels.

The assembly's logical output concatenates the child component sequences in the
declared split order. Qualify each component name as
`escape(split_name)/escape(child_component_name)`, where `escape` replaces `~`
with `~0`, then `/` with `~1`. This escaping is injective and performs no
Unicode normalization. Thus `train/features` and `validation/response` are
ordinary qualified names, and split `Test / α~` and column `signal/~` produce
`Test ~1 α~0/signal~1~0`. Native tables retain the original column names.

Component values, types, dimensions, validity, and sparse structure remain
unchanged. `expect.components` must name the complete qualified sequence in
order and must match each child recipe's shapes and types. Canonical form `1`
encodes that sequence using its existing rules. Names, order, membership, and
the absence of a response therefore participate in decoded verification.
Component or digest mismatches fail as `decoded-integrity`.

Clients return a mapping of exact split names to native table or sparse
datasets, with iteration in recipe order: Python and Julia expose
`DatasetSplits`, and R exposes the named list `datamonger_dataset_splits`.
`data["validation"]` in Python and Julia, or `data[["validation"]]` in R,
selects that provider split. `return_info` wraps this same mapping and records
all consumed artifact digests. Disabling decoded verification does not disable
artifact verification or recipe validation.

### Split tasks

For schema version `4`, classification and regression tasks may declare
feature-only split roles. Every split must declare features, a target, or both,
and at least one split in a supervised task must declare a target. Unsupervised
tasks still require features and forbid targets in every split. Top-level roles
retain the earlier requirements. A `named-splits` task must use split roles
whose keys select declared provider splits. Each role must refer to components
within that same split, using qualified names. Feature-array order remains
semantic. Task metadata never adds, removes, or transforms data.

The shared extension cases in
[`tests/conformance/named-splits.json`](../tests/conformance/named-splits.json)
exercise public client fetching, exact values and membership, feature-only and
empty test tables, provider names, component bytes, malformed recipes, and
verification failures.

## Named splits version 2

Manifest schema 12 adds named splits from one delimited table. Set `inputs.data`
to the table artifact. Under `options`, declare one `table` recipe with
`decoder: delimited-text`, its `decoder_version` (1 through 3, or 4 under
manifest schema 13), and its complete `options`. Declare a nonempty, ordered
`splits` array. Each entry has exactly `name`, `start`, and `stop`. Names are
nonempty and unique.

A split selects the rows from `start` up to but excluding `stop`. Count data
rows from zero after processing the table's preamble and header. Bounds are
exact integers from 0 through 2^53 − 1, and `start` must be at most `stop`.
Equal bounds select an empty table. Ranges may overlap or leave rows unselected.
Each split preserves source row order.

For example, Year Prediction MSD defines these splits over the headerless
`YearPredictionMSD.txt` member of the UCI archive.

```yaml
splits:
  - {name: train, start: 0, stop: 463715}
  - {name: test, start: 463715, stop: 515345}
```

Clients decode the entire table once and then select the rows. Invalid recipes
fail as `unsupported-decoder`. Malformed source rows and bounds beyond the
decoded row count fail as `decode`, even when decoded verification is disabled.

Version 2 uses the same split containers, component name qualification, task
roles, and canonical form as version 1. Component lengths must equal
`stop - start` for their split. The artifact digest covers the full input, and
the canonical digest covers the selected splits in recipe order.

## Named splits version 3

Manifest schema 15 adds named row ranges from one LIBSVM or SVMLight artifact.
Set `inputs.data` to the artifact. Under `options.sparse`, declare a complete
`libsvm` recipe with `decoder_version` 1, 2, or 3. Use the same ordered
`options.splits` array and zero-based, half-open ranges as version 2.

Clients decode and validate the entire artifact once. Each split selects the
same rows from the sparse matrix and the target vector, and from the metadata
vector when the Sector layout supplies one. The matrix retains its declared
column count and stores row offsets relative to the start of the split. Empty
ranges produce a matrix with zero rows and empty vectors. Overlapping ranges
repeat the selected rows in each split. A range that extends past the source
row count fails as `decode`, even when decoded verification is disabled.

Component names, task roles, and canonical form follow version 1. The row count
of each matrix and the length of each vector equal `stop - start`. Artifact
verification covers the entire input, and canonical verification covers the
selected components in recipe order.

## Graph tables and HIF version 1

Manifest and index schema 8 add `graph-tables` and `hif` decoder version 1. An
index may mix manifest versions 1 through 8. Both decoders accept artifact
compression `none`, `gzip`, and `bzip2`. Manifest schema 13 also accepts `xz`
artifact compression.

### Graph tables

Use modality `graph`. The `nodes` and `edges` inputs select CSV or TSV
artifacts. Options contain the boolean `directed` and a complete [delimited-text
version 1 recipe](#delimited-text-version-1) under each input role.

Nodes have a unique, non-null `id` column of type `int64` or `string`. Edges
have non-null `source` and `target` columns of the same type, and both must
refer to node IDs. An optional edge `id` follows the same rules as the node key.
All other columns are attributes. Both tables retain source row and column
order, including isolates, self-loops, and parallel edges.

### HIF

Use modality `hypergraph` and a single `data` input with artifact format `hif`.
Options contain the boolean `directed`, the `node_id` and `edge_id` types
(`int64` or `string`), and column specifications under `nodes`, `hyperedges`,
and `incidences`. Each specification contains a boolean `weight` and an ordered
array of `attributes` with `name` and `type`. Attribute types are `int64`,
`float64`, `string`, and `bool`.

The JSON artifact contains `incidences` and may contain `nodes`, `edges`,
`network-type`, and an object named `metadata`. Network type must match the
recipe and defaults to undirected when absent. Explicit entity records use
`node` or `edge` keys. Incidences use both and retain source order. Explicit
nodes and hyperedges come first in each table, followed by entities inferred in
first incidence order. Entity output keys are named `id`. Incidence output keys
are `node` and `edge`, followed by `direction` for directed hypergraphs.
Directed memberships use `head` or `tail`. Memberships must be unique, including
direction when present.

An enabled top-level `weight` produces a nullable float64 column after the
structural columns. Declared `attrs` follow in recipe order. Missing attributes
and weights are null, including on inferred entities. Attribute names must be
unique within each table and must avoid the table's structural names and any
enabled weight column. Undeclared attributes and weights are decode errors.

### Verification and client results

Canonical form 1 starts with a length-one, valid boolean vector named
`directed`. The ordered table columns follow, with names prefixed by `nodes/`,
then `edges/` for graphs or `hyperedges/` and `incidences/` for hypergraphs.
Public tables expose the original column names. Turning off decoded verification
still requires verified artifact bytes and valid topology.

## AHORN decoder version 1

Manifest schema 13 supports `ahorn` version 1 for undirected hypergraphs. Use
the `data` input role and the `ahorn` artifact format for single-network [AHORN
text files](https://ahorn.rwth-aachen.de/about/format/) with two or more members
per hyperedge.

The recipe declares `node_id` as `int64` or `string` and supplies `nodes` and
`hyperedges` column specifications in the same form as [HIF](#hif). The reader
processes UTF-8 lines in order and skips blank lines. An optional JSON object on
the first nonblank line contains dataset metadata. A `num-networks` field or a
later metadata record is an error.

A line containing a single ID declares a node. Node declarations must precede
hyperedges. Each hyperedge line lists its member IDs separated by commas with no
intervening whitespace. IDs cannot contain ASCII whitespace, control characters,
commas, or braces. Integer IDs use signed decimal notation. ASCII whitespace
separates IDs from an optional JSON object containing scalar attributes. A
`weight` field populates the weight column when enabled. Undeclared attributes,
duplicate node declarations, and duplicate memberships within one hyperedge are
errors.

Explicit nodes retain their declaration order. Inferred nodes follow in order of
first appearance and have null attributes. Each hyperedge has a distinct
zero-based `int64` ID in source order. Two lines with identical members produce
two hyperedges. Incidences retain member order within each hyperedge. Clients
return the same tables as HIF, with `directed` set to false, and verification
uses canonical form 1.

## Sparse label join version 1

Manifest schema 9 supports `sparse-label-join` version 1 for sparse feature
vectors and multilabel assignments that share document IDs.

The options are `feature_count` and `label_count` (positive integers at most
2^53 − 1), plus nonempty ordered arrays `train` and `test`. The arrays name the
vector input roles in shard order. The input roles consist of `labels` and the
roles in those arrays. Roles and their referenced artifacts must be distinct.

- The `label-assignments` artifact contains three fields per record,
  `label_code document_id 1`. Codes contain one or more ASCII letters or digits.
  The number of distinct codes must equal `label_count`.
- Each `id-sparse` vector record contains a document ID followed by zero or more
  LIBSVM v2 feature fields. Feature indices are one-based. Document IDs in both
  formats are positive signed-64-bit decimal integers with no leading zero.
  Fields are separated by ASCII whitespace within a physical line. Records use
  LF or CRLF, and the final line terminator may be omitted.

Each ID must occur in exactly one vector record across all shards and have at
least one assignment. Repeated document–label pairs and assignment IDs without
vectors are errors. Label columns follow lexicographic code order. Assigned
labels have value one and absent labels are structural zeros. Vector rows retain
their original order within each shard.

Canonical form 1 encodes the following components in order.

  | Component           | Logical type and shape                      |
  | ------------------- | ------------------------------------------- |
  | `train/features`    | float64 CSR with `feature_count` columns    |
  | `train/response`    | float64 CSR with `label_count` columns      |
  | `train/document_id` | int64 vector aligned with training rows     |
  | `test/features`     | float64 CSR with `feature_count` columns    |
  | `test/response`     | float64 CSR with `label_count` columns      |
  | `test/document_id`  | int64 vector aligned with test rows         |
  | `label_codes`       | string vector aligned with response columns |

Clients return named training and test splits. Each split exposes `features`,
`response`, `label_index_base` (0), `document_id`, and `label_codes`. Julia and
R use one-based native matrix indexing. Tasks refer to the feature and response
matrices by split.

## RDS version 1

Manifest schema 13 adds the top-level `rds` decoder version 1 for tabular
datasets. The sole input role is `data`, with artifact format `rds`. The
manifest declares compression in the usual way, including when a gzip file has
an `.rds` suffix. The decompressed stream must contain one XDR object in R
serialization version 2 or 3 and end after that object.

The options are `layout` and an ordered, nonempty `components` array. Each
selector has a unique output `name` and a `path` of exact, case-sensitive member
names. Each path segment must resolve to one list member. An empty path selects
a root atomic vector or matrix. For example, a selector for `X` can use
`{"name":"features","path":["X"]}`. A matrix selector may add `"axis":"rows"` or
`"axis":"columns"` to emit that axis's names as a string vector. The selected
axis must have names.

The `table` layout selects equal-length vector columns directly from a root data
frame and returns a native data frame. The `arrays` layout returns vectors and
matrices keyed by the output names. Table row names and matrix axis names carry
no implicit components. Matrices use row-major logical order for canonical form
1, preserving their R coordinates.

The decoder supports R logical, integer, double, and character values, along
with base compact integer and real sequences and deferred integer-to-string
coercions. Factors yield their level labels. R missing values clear the validity
bit, while ordinary NaN retains a set validity bit. Infinite values fail
decoding. Strings support ASCII, UTF-8, and Latin-1. Unsupported serialized
records, unsupported selected classes, and missing or ambiguous members fail
decoding.

## R workspace version 1

Manifest schema 13 adds the top-level `rdata` decoder version 1 for tabular
datasets. The sole input role is `data`, with artifact format `rdata` for both
`.rda` and `.RData` files. Declare compression in the artifact record. After
decompression, the stream must contain an `RDX2` or `RDX3` workspace with the
matching XDR serialization version.

Add `object` to the RDS version 1 options to name the object saved in the
workspace. The name must be nonempty and contain no NUL. The decoder compares
names exactly and fails if the name is absent or matches more than one object.
Component paths start at the selected object. For example, this recipe selects a
column from a saved data frame:

```yaml
decoder: rdata
decoder_version: 1
inputs:
  data: workspace
options:
  object: measurements
  layout: table
  components:
    - name: height
      path: [height]
```

The workspace must use the serialized data records supported by RDS version 1.
The decoder reads every entry and checks the end of the stream. The selected
components determine the canonical digest.

Set `object_class: ExpressionSet` with `layout: arrays` to read a Biobase
`ExpressionSet`. Paths select an assay by `[assayData, name]` or a column of an
`AnnotatedDataFrame` by `[phenoData, data, name]` or
`[featureData, data, name]`. Assays can be numeric matrices or data frames with
numeric columns. The latter yield binary64 matrices. Rows are features and
columns are samples. Set `axis: rows` or `axis: columns` on an assay selector to
return its identifiers.

Assay data can be a named list or a serialized environment with an empty parent.
The decoder reads S4 slots and environment bindings as serialized data. It
requires unique, nonempty character identifiers on both axes, matching metadata
row names in source order. Each selected assay must match `exprs` on both axes.
Selected metadata columns must be vectors with the matching axis length. Missing
values retain their R validity semantics.

## XLSX version 1

Manifest schema 13 supports `xlsx` decoder version 1 for tabular datasets. The
only input role is `data`. Its artifact has format `xlsx` and compression
`none`. The workbook itself is a ZIP package.

The options are `sheet` and `columns`. The sheet name is exact and
case-sensitive. The first row, starting at A1, must match the declared column
names in order. Declare each column with a unique `name` and a logical `type` of
`string`, `int64`, `float64`, or `bool`. The decoder emits one vector per
column. Data rows follow worksheet order through the last populated row. Missing
cells and interior blank rows produce nulls. A stored empty string is a valid
string. Populated cells outside the declared width are errors.

String columns decode SpreadsheetML string escapes, retain whitespace, and
render finite numeric cells as decimal text. Numeric columns require numeric
cells. `int64` requires a whole number in range. Boolean columns use Excel
boolean cells. Formula cells use their stored values. Excel error cells fail
decoding.

A string column may declare `format: excel-datetime`. Numeric cells in that
column are Excel date serials. The decoder uses the workbook's 1900 or 1904 date
system and rounds to milliseconds. The Gregorian date and time are formatted as
timezone-free ISO 8601 strings. Day 60 in the 1900 system is invalid because it
has no Gregorian date. A cell stored as an ISO date or date and time keeps its
local clock value, drops any UTC offset, and rounds to milliseconds. A date
alone starts at midnight.

## Parquet version 1

Manifest schema 13 supports `parquet` decoder version 1 for standalone tabular
datasets. The sole input role is `data`. Use a standalone Apache Parquet file
with artifact format `parquet` and compression `none`. The latter describes the
outer file. Parquet pages may use no compression, Snappy, Gzip, Brotli,
Zstandard, or LZ4.

The only option is `columns`, a nonempty ordered array. Each entry declares a
unique, nonempty `name` without NUL and a logical `type`. The file schema must
match all declared column names and their order exactly. Columns must be
required or optional fields at the root of the schema.

  | Parquet field                                                          | Datamonger type |
  | ---------------------------------------------------------------------- | --------------- |
  | Boolean                                                                | `bool`          |
  | Unannotated INT32 or INT64, or a signed or unsigned integer annotation | `int64`         |
  | FLOAT or DOUBLE                                                        | `float64`       |
  | BYTE_ARRAY annotated as STRING or UTF8                                 | `string`        |

Integers retain their exact value within the annotated range and the signed
64-bit output range. FLOAT values widen exactly to binary64. NaN remains valid,
and infinities are errors. Strings preserve UTF-8 bytes, including whitespace
and empty strings. Invalid UTF-8 and embedded NUL are errors. Nested or repeated
fields, other annotations and physical types, and external column chunks are
unsupported.

The decoder reads row groups in file order and preserves row order within each
group. Nulls clear the validity bit and use the canonical zero storage for their
type. A zero-row file produces one empty vector per declared column. Canonical
form 1 encodes the vectors in column order. Python, R, and Julia return native
data frames.

Invalid recipes fail as `unsupported-decoder`. Malformed files and file schemas
that disagree with the recipe fail as `decode`. A decoded digest or component
expectation mismatch fails as `decoded-integrity`.

## NumPy version 1

Manifest schema 13 supports `decoder: npy` with `decoder_version: 1` and
`modality: array`. The `options.components` list names the input roles in
canonical order. Each role maps to a `format: npy` artifact in `inputs` and
supplies one output component of the same name.

```yaml
decoder: npy
decoder_version: 1
inputs:
  noisy: noisy
  reference: reference
  pair_ids: pair-ids
options:
  components: [noisy, reference, pair_ids]
```

Each decompressed artifact or selected archive member contains exactly one
[NumPy format 1.0
array](https://numpy.org/doc/stable/reference/generated/numpy.lib.format.html).
The decoder accepts ranks 1 through 64, unsigned bytes (`|u1`), booleans (`|b1`
with bytes zero and one), and signed 64-bit integers and binary64 floating-point
values with explicit little or big byte order. It reads both C and Fortran
storage order and preserves coordinates. Empty axes and NaN are valid. Infinite
values fail decoding. All elements have a set validity bit. Object, structured,
and other unsupported dtypes, malformed headers, and incomplete or trailing
payloads fail decoding.

Expected components use `vector` for rank 1, `dense_matrix` for rank 2, and
`dense_array` with an ordered `shape` list for higher ranks. Verification uses
[canonical form 2](canonical-form-v2.md). Clients return named native arrays. R
uses raw arrays for unsigned bytes and its exact `datamonger_int64` type for
signed 64-bit integers.

For paired images of the same size, use matching `noisy` and `reference` arrays
with axes in pair, height, width, and channel order and a common `pair_ids`
vector. For an ordered image sequence, store `frame_ids` in the same order as
the first axis of `frames` and record the ID associated with `evaluation_mask`
in a length-one `evaluation_frame_id` vector.

## HDF5 version 1

Manifest schema 13 supports `decoder: hdf5` with `decoder_version: 1` and
`modality: array`. Use one `format: hdf5` artifact with `compression: none` as
the `data` input. Each entry in `options.components` supplies a unique component
name and an absolute dataset path. Use nonempty UTF-8 path segments. The decoder
rejects NUL bytes and the segments `.` and `..`. List the expected components in
the same order.

```yaml
decoder: hdf5
decoder_version: 1
inputs:
  data: observations
options:
  components:
  - name: samples
    path: /recording/samples
  - name: valid_mask
    path: /recording/valid_mask
```

The decoder reads simple dataspaces of rank 1 through 32 and preserves axis
order, including empty axes. Supported storage layouts are compact, contiguous,
and chunked. The decoder accepts the internal deflate, shuffle, and Fletcher32
filters. External links, external raw data, and virtual datasets fail decoding.

  | HDF5 datatype                                                 | Logical type                  |
  | ------------------------------------------------------------- | ----------------------------- |
  | IEEE binary32 or binary64                                     | `float64`                     |
  | Unsigned 8-bit integer                                        | `uint8`                       |
  | Signed 8-, 16-, 32-, or 64-bit integer                        | `int64`                       |
  | Unsigned 16-, 32-, or 64-bit integer                          | `int64` when every value fits |
  | One-byte integer enum with exactly `FALSE = 0` and `TRUE = 1` | `bool`                        |

Standard numeric types can use either byte order. NaN is a valid value, infinity
fails decoding, and all elements have a set validity bit. HDF5 storage fill
values are ordinary values. A `_FillValue` attribute that would substitute for
absent HDF5 fill metadata fails decoding. Other datatypes, including strings,
compound values, and other enums, fail decoding.

Expected components use `vector`, `dense_matrix`, or `dense_array` according to
their rank. Clients return named native arrays and verify them with [canonical
form 2](canonical-form-v2.md).

## GEO table version 1

Manifest schema 13 supports `decoder: geo-table` and `decoder_version: 1` for
standalone tabular datasets. The sole input role, `data`, references an artifact
with format `geo-table` and compression `none` or `gzip`.

Set `options.table` to `series-matrix` or `platform`. A Series Matrix table
starts after the exact line `!series_matrix_table_begin` and ends at the exact
line `!series_matrix_table_end`. Its tab-separated fields use double-quote
escaping. A SOFT platform table uses `!platform_table_begin` and
`!platform_table_end` and treats quotes as literal characters. The decoder reads
the first table of the selected kind and requires both markers. It skips leading
metadata and ignores content after the closing marker.

Declare each column's name and logical type in `options.columns`, in header
order. You can list exact missing tokens in `options.missing_values`. Header
matching, lexical conversion, row order, and canonical verification follow
[delimited text version 1](#delimited-text-version-1). The probe identifier is
an ordinary declared column and can be used to join measurements to platform
annotations.

## Dense text splits version 1

Manifest schema 15 supports `dense-text-splits` for headerless integer feature
matrices with optional separate label files. Set `options.feature_count` to the
positive feature width. The ordered `options.splits` array contains a unique,
nonempty `name` and a boolean `labeled` for each split.

Each split requires an input role named `<split>/features`. When `labeled` is
true, the split also requires `<split>/response`. Escape the split name as for
[named splits](#logical-output-and-verification). The input keys must match
these roles exactly. Use `format: whitespace-integers` for both feature and
response artifacts.

Each physical record has exactly `feature_count` fields for features or one
field for a response. Runs of ASCII spaces and tabs separate fields and may
appear at either end of the record. Records use LF or CRLF and may omit the
final terminator. Blank records are invalid. An empty artifact gives zero rows.
Fields are signed decimal integers in the int64 range and may use a leading
plus. Only zero itself may start with a zero digit.

Rows and feature columns retain their source order. A response file must have
the same number of rows as its feature matrix. There is no missing-value syntax.
In split order, canonical form 1 encodes the int64 dense matrix
`<split>/features` followed by the int64 vector `<split>/response` when present.
Tasks refer to those components using split roles.

Clients return the usual named split container, with a native matrix in
`features` and an optional vector in `response` for each split. An unlabeled
split has `None` in Python, `nothing` in Julia, or `NULL` in R.
