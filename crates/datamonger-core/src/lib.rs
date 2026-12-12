//! Strict, streaming implementations of Datamonger revision 1.
//!
//! This crate decodes verified artifacts into language-independent buffers and
//! writes the canonical verification stream without materializing another copy
//! of the dataset. Retrieval, registry selection, and caching belong to clients.
//!
//! ```
//! use datamonger_core::{canonical_sha256, decode_libsvm, LabelType, LibsvmOptions};
//! let options = LibsvmOptions {
//!     feature_count: 3,
//!     label_type: LabelType::Int64,
//!     target_name: "response".into(),
//! };
//! let components = decode_libsvm(&b"+1 1:0.5 3:2\n"[..], &options)?;
//! let digest = canonical_sha256(&components)?;
//! assert_eq!(digest.len(), 32);
//! # Ok::<(), datamonger_core::Error>(())
//! ```

mod canonical;
mod compression;
mod decode;
mod dense_text;
mod error;
mod graph;
mod hdf5;
mod model;
mod npy;
mod parquet;
mod rds;
mod sparse_arff;
mod tar;
mod xlsx;

pub use canonical::{
    canonical_sha256, canonical_sha256_version, canonical_sha256_with_control, write_canonical,
    write_canonical_version, write_canonical_with_control, EMIT_BYTES,
};
pub use compression::{
    artifact_reader, artifact_reader_with_options, decode_gzip_single_member, zip_member_reader,
    ArtifactReaderOptions, Compression,
};
pub use decode::{
    decode_delimited, decode_delimited_with_control, decode_delimited_with_layout,
    decode_delimited_with_layout_and_control, decode_delimited_with_options, decode_geo_table_v1,
    decode_libsvm, decode_libsvm_multilabel_with_control, decode_libsvm_split,
    decode_libsvm_split_version_with_control, decode_libsvm_split_version_with_options,
    decode_libsvm_split_with_control, decode_libsvm_split_with_options,
    decode_libsvm_version_with_control, decode_libsvm_version_with_options,
    decode_libsvm_with_control, decode_libsvm_with_options, decode_literal_tsv_with_control,
    decode_sector, decode_sector_split, decode_sparse_label_join,
    decode_svmlight_ranking_with_control, parse_binary64, Column, DecodeOptions, DelimitedLayout,
    DelimitedOptions, GeoTableOptions, LabelType, LibsvmMultilabelOptions, LibsvmOptions,
};
pub use dense_text::{decode_dense_text_splits, DenseTextOptions};
pub use error::{Error, ErrorKind, Result};
pub use graph::{
    assemble_graph, assemble_hypergraph, decode_ahorn_v1, decode_hif, HifColumns, HifOptions,
};
pub use hdf5::{decode_hdf5_v1, Hdf5Options};
pub use model::{Component, DataType, Shape, Values};
pub use npy::{decode_npy_v1, NpyOptions};
pub use parquet::{decode_parquet_v1, ParquetOptions};
pub use rds::{decode_rdata_v1, decode_rds_v1, RDataOptions, RdsOptions};
pub use sparse_arff::{decode_sparse_arff_v1, SparseArffOptions};
pub use tar::tar_member_reader;
pub use xlsx::{decode_xlsx_v1, XlsxOptions};

/// A caller-supplied cancellation checkpoint. Implementations must return errors
/// normally rather than unwind or jump across runtime boundaries.
pub trait Control {
    /// Check whether decoding or serialization should continue.
    fn checkpoint(&mut self) -> Result<()>;
}

impl<F: FnMut() -> Result<()>> Control for F {
    fn checkpoint(&mut self) -> Result<()> {
        self()
    }
}
