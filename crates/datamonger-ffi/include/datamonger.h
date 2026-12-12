#ifndef DATAMONGER_H
#define DATAMONGER_H
#include <stddef.h>
#include <stdint.h>
#ifdef _WIN32
#define DM_API __declspec(dllimport)
#else
#define DM_API
#endif
#ifdef __cplusplus
extern "C" {
#endif

/* ABI 1. All structs use the platform C layout and native byte order.
 * Borrowed input buffers must be aligned, readable, and immutable for the call.
 * Lengths count elements, not bytes, except in DmBytes. NULL is allowed only
 * for empty buffers. UTF-8 strings are length-delimited, including embedded NULs.
 * No input pointer is retained. No Rust panic unwinds into the caller.
 * Calls are independent and may run concurrently; a result may only be freed
 * once, after all users of its views have finished. */
typedef struct { const uint8_t *data; size_t len; } DmBytes;
typedef struct { const uint64_t *data; size_t len; } DmU64s;
/* Types: 1=float64, 2=int64, 3=UTF-8 string, 4=bool (one uint8_t, 0 or 1), 5=uint8 (canonical form 2). */
typedef struct { DmBytes name; uint32_t data_type; } DmColumn;
typedef struct {
    uint32_t delimiter; /* ASCII comma, semicolon, or tab. */
    const DmColumn *columns;
    size_t column_count;
    const DmBytes *missing_values;
    size_t missing_count;
} DmDelimitedOptions;
typedef struct {
    uint64_t feature_count;
    uint32_t label_type;
    DmBytes target_name;
} DmLibsvmOptions;
typedef struct {
    uint64_t feature_count;
    uint64_t label_count;
    uint64_t label_index_base;
    DmBytes target_name;
} DmLibsvmMultilabelOptions;
/* Compression: 0=none, 1=gzip, 2=bzip2, 3=ZIP member, 4=xz, 5=TAR XZ member, 6=TAR bzip2 member. */
/* Compression tags 0, 1, 2, and 4 take a UTF-8 path. Tags 3, 5, and 6 take UTF-8
 * path, one NUL byte, and the full archive member name, in a single DmBytes. */
typedef struct { DmBytes path; uint32_t compression; } DmArtifact;
uint32_t dm_supports_zip_members(void);
uint32_t dm_supports_tar_members(void);
uint32_t dm_supports_xz_artifacts(void);
typedef struct {
    DmBytes name;
    uint32_t kind; /* 1=vector, 2=sparse matrix (CSR), 3=dense matrix, 4=dense array. */
    uint32_t data_type;
    uint64_t rows; /* Vector length for vectors. */
    uint64_t columns; /* 1 for vectors. */
    const void *values; /* double*, int64_t*, DmBytes*, or uint8_t*. */
    size_t len;
    DmBytes valid; /* One 0/1 byte per value; empty for sparse matrices. */
    DmU64s row_offsets; /* Zero-based; empty for vectors and dense matrices. */
    DmU64s column_indices; /* Zero-based; empty for nonsparse components. */
} DmComponent;
/* For kind 4 use dimensions and zero rows and columns. Otherwise dimensions is empty. */
typedef struct { DmComponent component; DmU64s dimensions; } DmComponentV2;
typedef struct DmResult DmResult;
typedef struct { const DmComponent *columns; size_t count; } DmTable;
typedef struct {
    const DmColumn *attributes;
    size_t count;
    uint32_t weight; /* Include the top-level weight column (0 or 1). */
} DmHifColumns;
typedef struct {
    uint32_t directed; /* 0=undirected, 1=directed. */
    uint32_t node_id; /* 2=int64, 3=UTF-8 string. */
    uint32_t edge_id;
    DmHifColumns nodes;
    DmHifColumns hyperedges;
    DmHifColumns incidences;
} DmHifOptions;

DM_API uint32_t dm_abi_version(void);
/* Results contain direction followed by qualified table columns. The table
 * inputs contain unqualified vector columns and are copied for the call. */
DM_API DmResult *dm_assemble_graph(uint32_t directed, DmTable nodes, DmTable edges);
DM_API DmResult *dm_assemble_hypergraph(uint32_t directed, DmTable nodes,
                                      DmTable hyperedges, DmTable incidences);
DM_API DmResult *dm_validate_npy_v1(DmBytes options);
/* Inputs follow options.components order. compute_digest is 0 or 1. */
DM_API DmResult *dm_decode_npy_v1(const DmArtifact *inputs, size_t count,
                                 DmBytes options, uint32_t compute_digest);
DM_API DmResult *dm_validate_hdf5_v1(DmBytes options);
/* The artifact must be uncompressed. compute_digest is 0 or 1. */
DM_API DmResult *dm_decode_hdf5_v1(DmArtifact, DmBytes options,
                                  uint32_t compute_digest);
DM_API DmResult *dm_validate_xlsx_v1(DmBytes options);
DM_API DmResult *dm_decode_xlsx_v1(DmArtifact, DmBytes options);
DM_API DmResult *dm_validate_geo_table_v1(DmBytes options);
DM_API DmResult *dm_decode_geo_table_v1(DmArtifact artifact, DmBytes options);

DM_API DmResult *dm_validate_parquet_v1(DmBytes options);
DM_API DmResult *dm_decode_parquet_v1(DmArtifact, DmBytes options);
DM_API DmResult *dm_validate_sparse_arff_v1(DmBytes options);
DM_API DmResult *dm_decode_sparse_arff_v1(DmArtifact artifact, DmBytes options);
DM_API DmResult *dm_validate_rds_v1(DmBytes options);
DM_API DmResult *dm_decode_rds_v1(DmArtifact, DmBytes options);
DM_API DmResult *dm_validate_rdata_v1(DmBytes options);
DM_API DmResult *dm_decode_rdata_v1(DmArtifact, DmBytes options);
DM_API DmResult *dm_decode_hif(DmArtifact, DmHifOptions);
DM_API DmResult *dm_decode_ahorn_v1(DmArtifact, uint32_t node_id,
                                    DmHifColumns nodes, DmHifColumns hyperedges);
DM_API DmResult *dm_decode_delimited(DmArtifact, DmDelimitedOptions);
/* Skip leading physical lines, then read a column header (1) or data (0). */
DM_API DmResult *dm_decode_delimited_v3(DmArtifact, DmDelimitedOptions,
                                       uint32_t header, uint32_t skip_lines);
/* The v3 layout with literal fields and a tab delimiter. */
DM_API DmResult *dm_decode_delimited_v4(DmArtifact, DmDelimitedOptions,
                                       uint32_t header, uint32_t skip_lines);
DM_API DmResult *dm_decode_libsvm(DmArtifact, DmLibsvmOptions, DmBytes prefix);
DM_API DmResult *dm_decode_libsvm_split(DmArtifact train, DmArtifact test, DmLibsvmOptions);
/* Version 2 omits feature values that round to zero. */
DM_API DmResult *dm_decode_libsvm_v2(DmArtifact, DmLibsvmOptions, DmBytes prefix);
DM_API DmResult *dm_decode_libsvm_split_v2(DmArtifact train, DmArtifact test, DmLibsvmOptions);
/* LIBSVM version 3 also accepts spaces and tabs after the colon and partial decimals. */
DM_API DmResult *dm_decode_libsvm_v3(DmArtifact, DmLibsvmOptions, DmBytes prefix);
DM_API DmResult *dm_decode_libsvm_split_v3(DmArtifact train, DmArtifact test, DmLibsvmOptions);
DM_API DmResult *dm_decode_sector(DmArtifact, DmLibsvmOptions, DmBytes prefix);
DM_API DmResult *dm_decode_sector_split(DmArtifact train, DmArtifact test, DmLibsvmOptions);
DM_API DmResult *dm_decode_svmlight_ranking(DmArtifact, DmLibsvmOptions, uint64_t index_base);
DM_API DmResult *dm_decode_libsvm_multilabel(DmArtifact, DmLibsvmMultilabelOptions);
/* Inputs are label assignments, then training vector shards, then test shards. */
DM_API DmResult *dm_decode_dense_text_splits(const DmArtifact *inputs, size_t input_count,
                                             DmBytes options);
DM_API DmResult *dm_decode_sparse_label_join(const DmArtifact *inputs, size_t input_count,
                                           size_t train_shards, uint64_t feature_count,
                                           uint64_t label_count);
/* emit_bytes=0 streams the digest without allocating a canonical byte buffer;
 * emit_bytes=1 also returns canonical bytes. Components are copied for the call. */
DM_API DmResult *dm_canonical(const DmComponent *, size_t count, uint32_t emit_bytes);
DM_API DmResult *dm_canonical_v2(const DmComponentV2 *, size_t count, uint32_t emit_bytes);
/* Status: 0=OK, 1=unsupported decoder, 2=decode (including artifact I/O),
 * 3=decoded integrity, 4=internal panic. Error messages are diagnostic text.
 * Every operation returns an owned result, including on failure. A NULL result
 * passed to an accessor is treated as an internal error or an empty view.
 * All returned buffers belong to the result and expire at dm_result_free().
 * Never write to or free an individual view. Accessors do not allocate. */
DM_API uint32_t dm_result_status(const DmResult *);
DM_API DmBytes dm_result_error(const DmResult *);
DM_API size_t dm_result_count(const DmResult *);
DM_API const DmComponent *dm_result_component(const DmResult *, size_t index);
/* Borrowed dimensions for kind 4. All other components return an empty view. */
DM_API DmU64s dm_result_dimensions(const DmResult *, size_t index);
/* A SHA-256 digest (32 raw bytes) is available on canonical results and
 * NumPy results requested with compute_digest=1. */
DM_API DmBytes dm_result_digest(const DmResult *);
DM_API DmBytes dm_result_bytes(const DmResult *);
DM_API void dm_result_free(DmResult *); /* NULL is a no-op. */
#ifdef __cplusplus
}
#endif
#endif
