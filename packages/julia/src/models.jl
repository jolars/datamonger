"""A release location and strong selector for one immutable registry index."""
struct Registry
    release::String
    index_sha256::String
    index_url::String
    schema_version::Int

    function Registry(release, index_sha256, index_url, schema_version=1)
        release isa AbstractString && index_sha256 isa AbstractString &&
            index_url isa AbstractString ||
            throw(RegistryRetrievalError("registry selector fields must be strings"))
        schema_version isa Integer && !(schema_version isa Bool) ||
            throw(UnsupportedRegistryError("selector schema version must be an integer"))
        registry = new(
            String(release),
            String(index_sha256),
            String(index_url),
            Int(schema_version),
        )
        validate_registry_selector(registry)
        return registry
    end
end

"""Reproducibility metadata for a completed fetch."""
struct FetchInfo
    dataset_id::String
    registry_release::String
    registry_index_sha256::String
    artifact_digests::Dict{String,String}
    verification::Symbol
    canonical_form::Union{Nothing,Int}
    canonical_digest::Union{Nothing,String}
    citations::Vector{Dict{String,Any}}
    citation_instructions::Union{Nothing,String}
    preprocessing::Union{Nothing,Dict{String,Any}}
end

"""Registry metadata for one resolved dataset version."""
struct DataInfo
    dataset_id::String
    source::String
    name::String
    version::String
    registry_release::String
    registry_index_sha256::String
    title::String
    description::String
    modality::String
    provenance::Dict{String,Any}
    license::Dict{String,Any}
    artifacts::Vector{Dict{String,Any}}
    representation::Dict{String,Any}
    expected_components::Vector{Dict{String,Any}}
    verification_records::Vector{Dict{String,Any}}
    related::Vector{Dict{String,Any}}
    tasks::Vector{Dict{String,Any}}
    citations::Vector{Dict{String,Any}}
    citation_instructions::Union{Nothing,String}
    preprocessing::Union{Nothing,Dict{String,Any}}
end

"""A read-only row-compressed sparse matrix for exceptionally wide data."""
struct CSRMatrix <: AbstractMatrix{Float64}
    rows::Int
    columns::Int
    row_offsets::Vector{Int}
    column_indices::Vector{Int}
    values::Vector{Float64}
end

Base.size(matrix::CSRMatrix) = (matrix.rows, matrix.columns)
SparseArrays.nnz(matrix::CSRMatrix) = length(matrix.values)

function Base.getindex(matrix::CSRMatrix, row::Int, column::Int)
    checkbounds(matrix, row, column)
    lower = matrix.row_offsets[row] + 1
    upper = matrix.row_offsets[row + 1]
    target = column - 1
    position = lower + searchsortedfirst(@view(matrix.column_indices[lower:upper]), target) - 1
    return position <= upper && matrix.column_indices[position] == target ?
           matrix.values[position] : 0.0
end

"""A sparse feature matrix, its exact response vector, and optional source metadata."""
struct SparseDataset{T<:Union{Int64,Float64},M<:AbstractMatrix{Float64}}
    features::M
    response::Vector{T}
    metadata::Union{Nothing,Vector{Int64}}
end

SparseDataset(features, response) = SparseDataset(features, response, nothing)
SparseDataset{T,M}(features, response) where {T,M} =
    SparseDataset{T,M}(features, response, nothing)

"""Separate training and test sparse datasets."""
struct SparseDatasetSplit{T<:Union{Int64,Float64},M1<:AbstractMatrix{Float64},M2<:AbstractMatrix{Float64}}
    train::SparseDataset{T,M1}
    test::SparseDataset{T,M2}
end

"""
Sparse features and class indicators aligned by observation.

Sparse label joins also supply `document_id` in row order and `label_codes`
in response column order.
"""
struct MultilabelSparseDataset{F<:AbstractMatrix{Float64},R<:AbstractMatrix{Float64}}
    features::F
    response::R
    label_index_base::Int
    document_id::Union{Nothing,Vector{Int64}}
    label_codes::Union{Nothing,Vector{String}}
end

MultilabelSparseDataset(features, response, label_index_base) =
    MultilabelSparseDataset(features, response, label_index_base, nothing, nothing)

"""Sparse features, relevance scores, and row-aligned query IDs."""
struct RankingSparseDataset{T<:Union{Int64,Float64},M<:AbstractMatrix{Float64}}
    features::M
    response::Vector{T}
    query_id::Vector{Int64}
end

"""A graph with node and edge tables in source order."""
struct GraphDataset
    directed::Bool
    nodes::DataFrame
    edges::DataFrame
end

"""A hypergraph with node, hyperedge, and incidence tables."""
struct HypergraphDataset
    directed::Bool
    nodes::DataFrame
    hyperedges::DataFrame
    incidences::DataFrame
end

"""A dense integer feature matrix and optional row-aligned labels."""
struct DenseDataset
    features::Matrix{Int64}
    response::Union{Nothing,Vector{Int64}}
end

const SplitData = Union{DataFrame,DenseDataset,SparseDataset,MultilabelSparseDataset,RankingSparseDataset}

"""Provider-named splits in recipe order, accessed with `data["validation"]`."""
struct DatasetSplits <: AbstractDict{String,SplitData}
    names::Vector{String}
    splits::Dict{String,SplitData}
end

Base.length(data::DatasetSplits) = length(data.names)
Base.getindex(data::DatasetSplits, name) = data.splits[name]
Base.get(data::DatasetSplits, name, default) = get(data.splits, name, default)
Base.get(default::Union{Function,Type}, data::DatasetSplits, name) =
    get(default, data.splits, name)
Base.keys(data::DatasetSplits) = copy(data.names)
Base.haskey(data::DatasetSplits, name) = haskey(data.splits, name)
Base.iterate(data::DatasetSplits, state=1) = state > length(data) ? nothing :
    (data.names[state] => data[data.names[state]], state + 1)

"""Decoded data together with its reproducibility metadata."""
struct FetchResult{T}
    data::T
    info::FetchInfo
end

"""One inspected registry or artifact cache entry."""
struct CacheEntry
    kind::Symbol
    sha256::String
    size::Int64
    modified_at::DateTime
    path::String
    valid::Bool
    datasets::Vector{String}
    registry_release::Union{Nothing,String}
end

"""A point-in-time inventory of the Julia client's cache."""
struct CacheInfo
    location::String
    total_size::Int64
    entries::Vector{CacheEntry}
end

"""The entries removed or skipped by manual cache eviction."""
struct CacheCleanResult
    location::String
    removed::Vector{CacheEntry}
    skipped::Vector{CacheEntry}
    bytes_removed::Int64
end

abstract type LogicalComponent end

struct LogicalVector <: LogicalComponent
    name::String
    logical_type::String
    values::AbstractVector
    valid::BitVector

    function LogicalVector(name, logical_type, values, valid)
        length(values) == length(valid) ||
            throw(ArgumentError("logical values and validity must have equal lengths"))
        return new(String(name), String(logical_type), values, BitVector(valid))
    end
end

struct LogicalDenseMatrix <: LogicalComponent
    name::String
    logical_type::String
    rows::Int
    columns::Int
    values::AbstractVector
    valid::BitVector

    function LogicalDenseMatrix(name, logical_type, rows, columns, values, valid)
        rows >= 0 && columns >= 0 ||
            throw(ArgumentError("dense dimensions must be nonnegative"))
        length(values) == rows * columns == length(valid) ||
            throw(ArgumentError("dense values, validity, and dimensions must agree"))
        return new(
            String(name),
            String(logical_type),
            Int(rows),
            Int(columns),
            values,
            BitVector(valid),
        )
    end
end

struct LogicalDenseArray <: LogicalComponent
    name::String
    logical_type::String
    shape::Tuple{Vararg{Int}}
    values::AbstractVector
    valid::BitVector
end

struct LogicalSparseMatrix <: LogicalComponent
    name::String
    rows::Int
    columns::Int
    row_offsets::Vector{Int}
    column_indices::Vector{Int}
    values::Vector{Float64}
end

struct Decoded{T,C<:Tuple}
    data::T
    components::C
end
