# These isbits layouts mirror C ABI 1 in datamonger.h. All input buffers are
# rooted through each call, and every result is copied before its Rust owner dies.
struct _NativeBytes
    data::Ptr{UInt8}
    len::Csize_t
end
_NativeBytes(value::Union{String,Vector{UInt8}}) = _NativeBytes(pointer(value), sizeof(value))
const _EMPTY_BYTES = _NativeBytes(C_NULL, 0)

struct _NativeU64s
    data::Ptr{UInt64}
    len::Csize_t
end
_NativeU64s(values::Vector{UInt64}) = _NativeU64s(pointer(values), length(values))
const _EMPTY_U64S = _NativeU64s(C_NULL, 0)

struct _NativeColumn
    name::_NativeBytes
    data_type::UInt32
end
struct _NativeHifColumns
    attributes::Ptr{_NativeColumn}
    count::Csize_t
    weight::UInt32
end
struct _NativeHifOptions
    directed::UInt32
    node_id::UInt32
    edge_id::UInt32
    nodes::_NativeHifColumns
    hyperedges::_NativeHifColumns
    incidences::_NativeHifColumns
end
struct _NativeDelimitedOptions
    delimiter::UInt32
    columns::Ptr{_NativeColumn}
    column_count::Csize_t
    missing_values::Ptr{_NativeBytes}
    missing_count::Csize_t
end
struct _NativeLibsvmOptions
    feature_count::UInt64
    label_type::UInt32
    target_name::_NativeBytes
end
struct _NativeLibsvmMultilabelOptions
    feature_count::UInt64
    label_count::UInt64
    label_index_base::UInt64
    target_name::_NativeBytes
end

function _supports_libsvm_multilabel()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_libsvm_multilabel) != C_NULL
end

function _supports_delimited_v3()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_delimited_v3) != C_NULL
end

function _supports_delimited_v4()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_delimited_v4) != C_NULL
end

function _supports_dense_text_splits()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_dense_text_splits) != C_NULL
end

function _supports_sparse_label_join()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_sparse_label_join) != C_NULL
end

function _supports_svmlight_ranking()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_svmlight_ranking) != C_NULL
end

struct _NativeArtifact
    path::_NativeBytes
    compression::UInt32
end
struct _NativeComponent
    name::_NativeBytes
    kind::UInt32
    data_type::UInt32
    rows::UInt64
    columns::UInt64
    values::Ptr{Cvoid}
    len::Csize_t
    valid::_NativeBytes
    row_offsets::_NativeU64s
    column_indices::_NativeU64s
end

const _NATIVE_TYPES = Dict("float64" => UInt32(1), "int64" => UInt32(2),
                           "string" => UInt32(3), "bool" => UInt32(4))
const _NATIVE_LIBRARY = Ref{Ptr{Cvoid}}(C_NULL)
const _NATIVE_LOCK = ReentrantLock()

function _native_library_path()
    artifact_toml = joinpath(@__DIR__, "..", "deps", "Artifacts.toml")
    isfile(artifact_toml) && return _local_native_library_path(artifact_toml)
    Datamonger_jll.is_available() || error(
        "Datamonger_jll has no native library for this platform. " *
        "For a source checkout, run tools/dm_julia_core.jl with Julia.",
    )
    return Datamonger_jll.get_libdatamonger_ffi_path()
end

function _local_native_library_path(artifact_toml)
    hash = artifact_hash("datamonger_core", artifact_toml)
    hash === nothing && error(
        "No local Datamonger native artifact for this platform. " *
        "For a source checkout, run tools/dm_julia_core.jl with Julia.",
    )
    # Package installation owns executable downloads, including when the first
    # decode is offline. Runtime calls must never initiate that installation.
    artifact_exists(hash) || error(
        "Local Datamonger native artifact is not installed. Rebuild it with tools/dm_julia_core.jl.",
    )
    return joinpath(artifact_path(hash), "lib", "datamonger_ffi.$(Libdl.dlext)")
end

function _native_symbol(name)
    lock(_NATIVE_LOCK) do
        if _NATIVE_LIBRARY[] == C_NULL
            path = get(ENV, "DM_JULIA_CORE_LIBRARY", "")
            isempty(path) && (path = _native_library_path())
            handle = Libdl.dlopen(path)
            version = try
                ccall(Libdl.dlsym(handle, :dm_abi_version), UInt32, ())
            catch
                Libdl.dlclose(handle)
                rethrow()
            end
            if version != 1
                Libdl.dlclose(handle)
                error("Unsupported Datamonger C ABI $version; expected 1")
            end
            _NATIVE_LIBRARY[] = handle
        end
        return Libdl.dlsym(_NATIVE_LIBRARY[], name)
    end
end

function _supports_libsvm_v2()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_libsvm_v2) != C_NULL &&
           Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_libsvm_split_v2) != C_NULL
end

function _supports_libsvm_v3()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_libsvm_v3) != C_NULL &&
           Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_libsvm_split_v3) != C_NULL
end

function _supports_sector()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_sector) != C_NULL &&
           Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_decode_sector_split) != C_NULL
end

function _copy_native(::Type{T}, data::Ptr, len::Integer) where {T}
    len == 0 && return T[]
    return copy(unsafe_wrap(Vector{T}, Ptr{T}(data), Int(len); own=false))
end
_copy_native(bytes::_NativeBytes) = _copy_native(UInt8, bytes.data, bytes.len)
_native_string(bytes::_NativeBytes) = String(_copy_native(bytes))

function _with_native_result(f, result; canonical=false)
    result == C_NULL && error("Datamonger native library returned a null result")
    try
        status = ccall(_native_symbol(:dm_result_status), UInt32, (Ptr{Cvoid},), result)
        if status != 0
            message = _native_string(ccall(
                _native_symbol(:dm_result_error), _NativeBytes, (Ptr{Cvoid},), result,
            ))
            status == 1 && throw(UnsupportedDecoderError(message))
            status == 3 && throw(DecodedIntegrityError(message))
            status == 2 && throw(canonical ? DecodedIntegrityError(message) : DecodeError(message))
            error("Datamonger native library failed: $message")
        end
        return f(result)
    finally
        ccall(_native_symbol(:dm_result_free), Cvoid, (Ptr{Cvoid},), result)
    end
end

function _native_components(result)
    count = ccall(_native_symbol(:dm_result_count), Csize_t, (Ptr{Cvoid},), result)
    return Tuple(map(0:(Int(count) - 1)) do index
        view = unsafe_load(ccall(
            _native_symbol(:dm_result_component), Ptr{_NativeComponent},
            (Ptr{Cvoid}, Csize_t), result, index,
        ))
        name = _native_string(view.name)
        values = if view.data_type == 1
            _copy_native(Float64, view.values, view.len)
        elseif view.data_type == 2
            _copy_native(Int64, view.values, view.len)
        elseif view.data_type == 3
            _native_string.(_copy_native(_NativeBytes, view.values, view.len))
        elseif view.data_type == 5
            _copy_native(UInt8, view.values, view.len)
        else
            Bool.(_copy_native(UInt8, view.values, view.len))
        end
        if view.kind == 2
            return LogicalSparseMatrix(
                name, Int(view.rows), Int(view.columns),
                Int.(_copy_native(UInt64, view.row_offsets.data, view.row_offsets.len)),
                Int.(_copy_native(UInt64, view.column_indices.data, view.column_indices.len)),
                values,
            )
        end
        logical_type = ("float64", "int64", "string", "bool", "uint8")[view.data_type]
        valid = Bool.(_copy_native(view.valid))
        if view.kind == 1
            return LogicalVector(name, logical_type, values, valid)
        end
        if view.kind == 4
            dimensions = ccall(_native_symbol(:dm_result_dimensions), _NativeU64s,
                (Ptr{Cvoid}, Csize_t), result, index)
            shape = Tuple(Int.(_copy_native(UInt64, dimensions.data, dimensions.len)))
            return LogicalDenseArray(name, logical_type, shape, values, BitVector(valid))
        end
        return LogicalDenseMatrix(name, logical_type, Int(view.rows), Int(view.columns), values, valid)
    end)
end

function _supports_zip_members()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_supports_zip_members) != C_NULL
end

function _supports_tar_members()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_supports_tar_members) != C_NULL
end

function _supports_xz_artifacts()
    _native_symbol(:dm_abi_version)
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], :dm_supports_xz_artifacts) != C_NULL
end

function _artifact_coding(artifact, schema)
    coding = get(artifact, "compression", nothing)
    if coding == "zip"
        member = get(artifact, "member", nothing)
        schema in (11, 12, 13, 14, 15) && member isa String && !isempty(member) && !occursin('\0', member) ||
            throw(UnsupportedDecoderError("invalid ZIP artifact declaration"))
        _supports_zip_members() ||
            throw(UnsupportedDecoderError("ZIP members require an updated native library"))
        return "zip:" * member
    end
    if coding in ("tar.xz", "tar.bz2")
        member = get(artifact, "member", nothing)
        schema in (13, 14, 15) && member isa String && !isempty(member) && !occursin('\0', member) ||
            throw(UnsupportedDecoderError("invalid TAR member declaration"))
        _supports_tar_members() ||
            throw(UnsupportedDecoderError("TAR members require an updated native library"))
        return coding * ":" * member
    end
    if coding == "xz"
        schema in (13, 14, 15) && !haskey(artifact, "member") ||
            throw(UnsupportedDecoderError("invalid XZ artifact declaration"))
        _supports_xz_artifacts() ||
            throw(UnsupportedDecoderError("XZ artifacts require an updated native library"))
        return coding
    end
    coding in ("none", "gzip", "bzip2") && !haskey(artifact, "member") ||
        throw(UnsupportedDecoderError("invalid artifact compression or ZIP member"))
    return coding
end

_archive_artifact_path(path, coding) =
    if startswith(coding, "zip:") || startswith(coding, "tar.xz:") || startswith(coding, "tar.bz2:")
        string(path, '\0', split(coding, ':'; limit=2)[2])
    else
        path
    end

function _native_artifact(path::String, compression)
    tag = compression == "none" ? 0 : compression == "gzip" ? 1 :
          compression == "bzip2" ? 2 : startswith(compression, "zip:") ? 3 :
          compression == "xz" ? 4 : startswith(compression, "tar.xz:") ? 5 :
          startswith(compression, "tar.bz2:") ? 6 :
          throw(UnsupportedDecoderError("unsupported artifact compression '$compression'"))
    return _NativeArtifact(_NativeBytes(path), tag)
end

function _native_component_views(components, roots)
    views = _NativeComponent[]
    for component in components
        name = component.name
        isvalid(name) || throw(DecodedIntegrityError("component names must be valid UTF-8"))
        tag = get(_NATIVE_TYPES, _logical_type(component), nothing)
        tag === nothing && throw(DecodedIntegrityError("unsupported canonical element type"))
        if component isa LogicalSparseMatrix
            component.rows >= 0 && component.columns >= 0 &&
                all(>=(0), component.row_offsets) && all(>=(0), component.column_indices) ||
                throw(DecodedIntegrityError("negative sparse dimensions or indices"))
            kind = 2
            rows, columns = component.rows, component.columns
            offsets = UInt64.(component.row_offsets)
            indices = UInt64.(component.column_indices)
            valid = UInt8[]
        else
            kind = component isa LogicalVector ? 1 : 3
            rows = kind == 1 ? length(component.values) : component.rows
            columns = kind == 1 ? 1 : component.columns
            offsets, indices = UInt64[], UInt64[]
            valid = UInt8.(component.valid)
        end
        string_values = String[]
        values = if component isa LogicalSparseMatrix
            Float64.(component.values)
        elseif tag == 1
            Float64[present ? Float64(value) : 0.0
                    for (value, present) in zip(component.values, component.valid)]
        elseif tag == 2
            Int64[present ? Int64(value) : Int64(0)
                  for (value, present) in zip(component.values, component.valid)]
        elseif tag == 3
            for (value, present) in zip(component.values, component.valid)
                text = present ? String(value) : ""
                isvalid(text) || throw(DecodedIntegrityError("logical strings must be valid UTF-8"))
                push!(string_values, text)
            end
            _NativeBytes.(string_values)
        else
            UInt8[present ? UInt8(value) : 0x00
                  for (value, present) in zip(component.values, component.valid)]
        end
        append!(roots, (name, values, string_values, valid, offsets, indices))
        push!(views, _NativeComponent(
            _NativeBytes(name), kind, tag, rows, columns, pointer(values), length(values),
            _NativeBytes(valid), _NativeU64s(offsets), _NativeU64s(indices),
        ))
    end
    return views
end

function _native_canonical(components, emit_bytes)
    roots = Any[]
    views = _native_component_views(components, roots)
    GC.@preserve roots views begin
        result = ccall(_native_symbol(:dm_canonical), Ptr{Cvoid},
            (Ptr{_NativeComponent}, Csize_t, UInt32), views, length(views), emit_bytes)
        return _with_native_result(result; canonical=true) do result
            symbol = emit_bytes ? :dm_result_bytes : :dm_result_digest
            return _copy_native(ccall(_native_symbol(symbol), _NativeBytes, (Ptr{Cvoid},), result))
        end
    end
end


struct _NativeTable
    columns::Ptr{_NativeComponent}
    count::Csize_t
end

_NativeTable(views::Vector{_NativeComponent}) = _NativeTable(pointer(views), length(views))

function _native_assemble_graph(directed, nodes, edges, incidences=nothing)
    roots = Any[]
    node_views = _native_component_views(nodes, roots)
    edge_views = _native_component_views(edges, roots)
    if incidences === nothing
        result = GC.@preserve roots node_views edge_views ccall(
            _native_symbol(:dm_assemble_graph), Ptr{Cvoid},
            (UInt32, _NativeTable, _NativeTable),
            directed, _NativeTable(node_views), _NativeTable(edge_views),
        )
    else
        incidence_views = _native_component_views(incidences, roots)
        result = GC.@preserve roots node_views edge_views incidence_views ccall(
            _native_symbol(:dm_assemble_hypergraph), Ptr{Cvoid},
            (UInt32, _NativeTable, _NativeTable, _NativeTable),
            directed, _NativeTable(node_views), _NativeTable(edge_views),
            _NativeTable(incidence_views),
        )
    end
    return _with_native_result(_native_components, result)
end

function _native_hif_columns(attributes, weight, roots)
    columns = _NativeColumn[]
    for (name, logical_type) in attributes
        push!(roots, name)
        push!(columns, _NativeColumn(_NativeBytes(name), _NATIVE_TYPES[logical_type]))
    end
    push!(roots, columns)
    return _NativeHifColumns(pointer(columns), length(columns), weight)
end

function _native_decode_hif(path::String, compression, directed, node_id, edge_id,
                            nodes, hyperedges, incidences)
    roots = Any[]
    options = _NativeHifOptions(
        directed, _NATIVE_TYPES[node_id], _NATIVE_TYPES[edge_id],
        _native_hif_columns(nodes..., roots),
        _native_hif_columns(hyperedges..., roots),
        _native_hif_columns(incidences..., roots),
    )
    path = _archive_artifact_path(path, compression)
    result = GC.@preserve path roots ccall(
        _native_symbol(:dm_decode_hif), Ptr{Cvoid}, (_NativeArtifact, _NativeHifOptions),
        _native_artifact(path, compression), options,
    )
    return _with_native_result(_native_components, result)
end

function _native_decode_ahorn_v1(path::String, compression, node_id, nodes, hyperedges)
    roots = Any[]
    node_columns = _native_hif_columns(nodes..., roots)
    edge_columns = _native_hif_columns(hyperedges..., roots)
    path = _archive_artifact_path(path, compression)
    result = GC.@preserve path roots ccall(
        _native_symbol(:dm_decode_ahorn_v1), Ptr{Cvoid},
        (_NativeArtifact, UInt32, _NativeHifColumns, _NativeHifColumns),
        _native_artifact(path, compression), _NATIVE_TYPES[node_id], node_columns, edge_columns,
    )
    return _with_native_result(_native_components, result)
end

function _supports_npy()
    _native_symbol(:dm_abi_version)
    return all(symbol -> Libdl.dlsym_e(_NATIVE_LIBRARY[], symbol) != C_NULL,
        (:dm_validate_npy_v1, :dm_decode_npy_v1, :dm_result_dimensions))
end

function _validate_npy_options(options::String)
    _supports_npy() || throw(UnsupportedDecoderError("NumPy requires an updated native artifact"))
    result = GC.@preserve options ccall(
        _native_symbol(:dm_validate_npy_v1), Ptr{Cvoid}, (_NativeBytes,), _NativeBytes(options))
    return _with_native_result(_ -> nothing, result)
end

function _native_decode_npy(paths, compressions, options::String, hash::Bool)
    encoded_paths = map(_archive_artifact_path, paths, compressions)
    artifacts = map(_native_artifact, encoded_paths, compressions)
    result = GC.@preserve encoded_paths artifacts options ccall(
        _native_symbol(:dm_decode_npy_v1), Ptr{Cvoid},
        (Ptr{_NativeArtifact}, Csize_t, _NativeBytes, UInt32),
        artifacts, length(artifacts), _NativeBytes(options), hash)
    return _native_array_result(result, hash)
end

function _supports_hdf5()
    _native_symbol(:dm_abi_version)
    return all(symbol -> Libdl.dlsym_e(_NATIVE_LIBRARY[], symbol) != C_NULL,
        (:dm_validate_hdf5_v1, :dm_decode_hdf5_v1, :dm_result_dimensions))
end

function _validate_hdf5_options(options::String)
    _supports_hdf5() || throw(UnsupportedDecoderError("HDF5 requires an updated native artifact"))
    result = GC.@preserve options ccall(
        _native_symbol(:dm_validate_hdf5_v1), Ptr{Cvoid}, (_NativeBytes,), _NativeBytes(options))
    return _with_native_result(_ -> nothing, result)
end

function _native_decode_hdf5(path::String, options::String, hash::Bool)
    result = GC.@preserve path options ccall(
        _native_symbol(:dm_decode_hdf5_v1), Ptr{Cvoid},
        (_NativeArtifact, _NativeBytes, UInt32),
        _native_artifact(path, "none"), _NativeBytes(options), hash)
    return _native_array_result(result, hash)
end

function _native_array_result(result, hash)
    return _with_native_result(result) do result
        digest = hash ? bytes2hex(_copy_native(ccall(_native_symbol(:dm_result_digest),
            _NativeBytes, (Ptr{Cvoid},), result))) : nothing
        return _native_components(result), digest
    end
end

function _supports_rds(workspace=false)
    _native_symbol(:dm_abi_version)
    decode = workspace ? :dm_decode_rdata_v1 : :dm_decode_rds_v1
    validate = workspace ? :dm_validate_rdata_v1 : :dm_validate_rds_v1
    return Libdl.dlsym_e(_NATIVE_LIBRARY[], decode) != C_NULL &&
           Libdl.dlsym_e(_NATIVE_LIBRARY[], validate) != C_NULL
end

_supports_rdata() = _supports_rds(true)

function _validate_rds_options(options::String, workspace)
    _supports_rds(workspace) ||
        throw(UnsupportedDecoderError("$(workspace ? "RData" : "RDS") requires an updated native artifact"))
    validate = workspace ? :dm_validate_rdata_v1 : :dm_validate_rds_v1
    result = GC.@preserve options ccall(
        _native_symbol(validate), Ptr{Cvoid}, (_NativeBytes,),
        _NativeBytes(options),
    )
    _with_native_result(_native_components, result)
    return nothing
end

function _native_decode_rds(path::String, compression, options::String, workspace)
    decode = workspace ? :dm_decode_rdata_v1 : :dm_decode_rds_v1
    path = _archive_artifact_path(path, compression)
    result = GC.@preserve path options ccall(
        _native_symbol(decode), Ptr{Cvoid}, (_NativeArtifact, _NativeBytes),
        _native_artifact(path, compression), _NativeBytes(options),
    )
    return _with_native_result(_native_components, result)
end


function _file_table_symbols(decoder)
    if decoder == "geo-table"
        return (:dm_validate_geo_table_v1, :dm_decode_geo_table_v1)
    elseif decoder == "xlsx"
        return (:dm_validate_xlsx_v1, :dm_decode_xlsx_v1)
    elseif decoder == "sparse-arff"
        return (:dm_validate_sparse_arff_v1, :dm_decode_sparse_arff_v1)
    end
    return (:dm_validate_parquet_v1, :dm_decode_parquet_v1)
end

function _supports_file_table(decoder)
    _native_symbol(:dm_abi_version)
    return all(name -> Libdl.dlsym_e(_NATIVE_LIBRARY[], name) != C_NULL,
               _file_table_symbols(decoder))
end

_supports_xlsx() = _supports_file_table("xlsx")
_supports_parquet() = _supports_file_table("parquet")

function _validate_file_table_options(decoder, label, options::String)
    _supports_file_table(decoder) ||
        throw(UnsupportedDecoderError("$label requires an updated native artifact"))
    symbol, _ = _file_table_symbols(decoder)
    result = GC.@preserve options ccall(
        _native_symbol(symbol), Ptr{Cvoid}, (_NativeBytes,),
        _NativeBytes(options),
    )
    _with_native_result(_native_components, result)
    return nothing
end

function _native_decode_file_table(decoder, path::String, options::String, compression)
    _, symbol = _file_table_symbols(decoder)
    path = _archive_artifact_path(path, compression)
    result = GC.@preserve path options ccall(
        _native_symbol(symbol), Ptr{Cvoid}, (_NativeArtifact, _NativeBytes),
        _native_artifact(path, compression), _NativeBytes(options),
    )
    return _with_native_result(_native_components, result)
end
