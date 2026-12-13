function _validate_delimited_options(options::AbstractDict, decoder_version=1)
    decoder_version isa Integer && !(decoder_version isa Bool) && decoder_version in (1, 2, 3, 4) ||
        throw(UnsupportedDecoderError("unsupported delimited-text version"))
    required = Set(["encoding", "delimiter", "header", "quote", "escape", "row_order", "columns"])
    allowed = union(required, Set(["missing_values"]))
    decoder_version >= 3 && push!(allowed, "skip_lines")
    keys_set = Set(String.(keys(options)))
    issubset(required, keys_set) && issubset(keys_set, allowed) ||
        throw(UnsupportedDecoderError("invalid delimited-text option fields"))
    quote_character = decoder_version == 4 ? nothing : "\""
    escape = decoder_version == 4 ? "none" : "double"
    options["encoding"] == "utf-8" &&
        isequal(options["quote"], quote_character) && options["escape"] == escape &&
        options["row_order"] == "source" ||
        throw(UnsupportedDecoderError("unsupported delimited-text options"))
    header = options["header"]
    header isa Bool && (decoder_version >= 3 || header) ||
        throw(UnsupportedDecoderError("unsupported header option"))
    skip_lines = get(options, "skip_lines", 0)
    skip_lines isa Integer && !(skip_lines isa Bool) && 0 <= skip_lines <= typemax(UInt32) ||
        throw(UnsupportedDecoderError("skip_lines must be an unsigned 32-bit integer"))
    delimiter_string = options["delimiter"]
    delimiter_string in (decoder_version == 4 ? ("\t",) : (",", ";", "\t")) ||
        throw(UnsupportedDecoderError("unsupported delimiter"))
    columns = options["columns"]
    columns isa AbstractVector && !isempty(columns) ||
        throw(UnsupportedDecoderError("columns must be a nonempty array"))
    names = String[]
    types = String[]
    for column in columns
        column isa AbstractDict && Set(String.(keys(column))) == Set(["name", "type"]) ||
            throw(UnsupportedDecoderError("invalid column recipe"))
        name = get(column, "name", nothing)
        logical_type = get(column, "type", nothing)
        name isa String && !isempty(name) ||
            throw(UnsupportedDecoderError("column names must be nonempty strings"))
        logical_type in ("float64", "int64", "string", "bool") ||
            throw(UnsupportedDecoderError("unsupported logical column type"))
        push!(names, name)
        push!(types, logical_type)
    end
    length(unique(names)) == length(names) ||
        throw(UnsupportedDecoderError("column names must be unique"))
    missing_values = get(options, "missing_values", Any[])
    missing_values isa AbstractVector && all(value -> value isa String, missing_values) ||
        throw(UnsupportedDecoderError("missing_values must be an array of strings"))
    length(unique(missing_values)) == length(missing_values) ||
        throw(UnsupportedDecoderError("missing values must be unique"))
    return (only(codeunits(delimiter_string)), names, types, Set(String.(missing_values)), header, UInt32(skip_lines))
end

function _validate_libsvm_options(options::AbstractDict, decoder_version=1)
    expected = Set([
        "index_base",
        "feature_count",
        "duplicate_features",
        "label_type",
        "row_order",
        "target_name",
    ])
    sector = haskey(options, "layout")
    if sector
        decoder_version == 3 && options["layout"] == "sector" ||
            throw(UnsupportedDecoderError("layout must be sector with LIBSVM v3"))
        push!(expected, "layout")
    end
    Set(String.(keys(options))) == expected ||
        throw(UnsupportedDecoderError("invalid LIBSVM option fields"))
    options["index_base"] === (sector ? 0 : 1) &&
        options["duplicate_features"] == "error" &&
        options["row_order"] == "source" ||
        throw(UnsupportedDecoderError("unsupported LIBSVM options"))
    feature_count = options["feature_count"]
    feature_count isa Integer && !(feature_count isa Bool) &&
        1 <= feature_count <= 9007199254740991 ||
        throw(UnsupportedDecoderError("feature_count is invalid"))
    label_type = options["label_type"]
    label_type in ("int64", "float64") ||
        throw(UnsupportedDecoderError("label_type is invalid"))
    target_name = options["target_name"]
    target_name isa String && !isempty(target_name) && target_name != "features" ||
        throw(UnsupportedDecoderError("target_name is invalid"))
    sector && target_name == "metadata" &&
        throw(UnsupportedDecoderError("target_name must be distinct from metadata"))
    return (Int(feature_count), String(label_type), target_name, sector)
end

function decode_delimited(path, options::AbstractDict; compression="none", decoder_version=1)
    components = _decode_delimited_components(path, options, compression, decoder_version)
    return Decoded(_decoded_dataframe(components), components)
end

function _decode_delimited_components(path, options, compression, decoder_version)
    delimiter, names, types, missing_values, header, skip_lines = _validate_delimited_options(options, decoder_version)
    if decoder_version == 3 && !_supports_delimited_v3()
        throw(UnsupportedDecoderError("delimited-text version 3 requires an updated native artifact"))
    end
    if decoder_version == 4 && !_supports_delimited_v4()
        throw(UnsupportedDecoderError("delimited-text version 4 requires an updated native artifact"))
    end
    path = String(path)
    missing_strings = collect(missing_values)
    missing_views = _NativeBytes.(missing_strings)
    columns = [_NativeColumn(_NativeBytes(name), _NATIVE_TYPES[type]) for (name, type) in zip(names, types)]
    path = _archive_artifact_path(path, compression)
    artifact = _native_artifact(path, compression)
    GC.@preserve path names missing_strings missing_views columns begin
        recipe = _NativeDelimitedOptions(delimiter, pointer(columns), length(columns),
                                         pointer(missing_views), length(missing_views))
        result = if decoder_version >= 3
            symbol = decoder_version == 4 ? :dm_decode_delimited_v4 : :dm_decode_delimited_v3
            ccall(_native_symbol(symbol), Ptr{Cvoid},
                  (_NativeArtifact, _NativeDelimitedOptions, UInt32, UInt32),
                  artifact, recipe, header, skip_lines)
        else
            ccall(_native_symbol(:dm_decode_delimited), Ptr{Cvoid},
                  (_NativeArtifact, _NativeDelimitedOptions), artifact, recipe)
        end
        return _with_native_result(_native_components, result)
    end
end

function _decoded_dataframe(components)
    native = map(components) do component
        T = eltype(component.values)
        values = Vector{Union{Missing,T}}(undef, length(component.values))
        for index in eachindex(values)
            values[index] = component.valid[index] ? component.values[index] : missing
        end
        Symbol(component.name) => values
    end
    return DataFrame(collect(native))
end

function _sparse_matrix(features)
    return if features.columns <= 10_000_000
        rows = Int[]
        for row in 1:features.rows
            append!(rows, fill(row, features.row_offsets[row + 1] - features.row_offsets[row]))
        end
        sparse(rows, features.column_indices .+ 1, features.values, features.rows, features.columns)
    else
        CSRMatrix(features.rows, features.columns, features.row_offsets,
                  features.column_indices, features.values)
    end
end

_sparse_dataset(features, response, metadata=nothing) =
    SparseDataset(_sparse_matrix(features), response.values,
                  isnothing(metadata) ? nothing : metadata.values)

function decode_libsvm(path, options::AbstractDict;
                       compression="none", prefix="", decoder_version=1)
    components = _decode_libsvm_components(path, options; compression, prefix, decoder_version)
    return Decoded(_sparse_dataset(components...), components)
end

function _decode_libsvm_components(path, options; compression, prefix="", decoder_version)
    typeof(decoder_version) === Int && decoder_version in (1, 2, 3) ||
        throw(UnsupportedDecoderError("unsupported LIBSVM version"))
    decoder_version == 3 && !_supports_libsvm_v3() &&
        throw(UnsupportedDecoderError("LIBSVM v3 requires an updated native artifact"))
    feature_count, label_type, target_name, sector = _validate_libsvm_options(options, decoder_version)
    sector && !_supports_sector() &&
        throw(UnsupportedDecoderError("the Sector layout requires an updated native artifact"))
    path, prefix = String(path), String(prefix)
    path = _archive_artifact_path(path, compression)
    artifact = _native_artifact(path, compression)
    GC.@preserve path prefix target_name begin
        recipe = _NativeLibsvmOptions(feature_count, _NATIVE_TYPES[label_type], _NativeBytes(target_name))
        symbol = sector ? :dm_decode_sector :
                 (:dm_decode_libsvm, :dm_decode_libsvm_v2, :dm_decode_libsvm_v3)[decoder_version]
        result = ccall(_native_symbol(symbol), Ptr{Cvoid},
            (_NativeArtifact, _NativeLibsvmOptions, _NativeBytes), artifact, recipe, _NativeBytes(prefix))
        return _with_native_result(_native_components, result)
    end
end

function decode_libsvm_split(train_path, test_path, options::AbstractDict;
                             train_compression="none", test_compression="none", decoder_version=1)
    typeof(decoder_version) === Int && decoder_version in (1, 2, 3) ||
        throw(UnsupportedDecoderError("unsupported LIBSVM version"))
    decoder_version == 3 && !_supports_libsvm_v3() &&
        throw(UnsupportedDecoderError("LIBSVM v3 requires an updated native artifact"))
    feature_count, label_type, target_name, sector = _validate_libsvm_options(options, decoder_version)
    sector && !_supports_sector() &&
        throw(UnsupportedDecoderError("the Sector layout requires an updated native artifact"))
    train_path, test_path = String(train_path), String(test_path)
    train_path = _archive_artifact_path(train_path, train_compression)
    test_path = _archive_artifact_path(test_path, test_compression)
    train = _native_artifact(train_path, train_compression)
    test = _native_artifact(test_path, test_compression)
    GC.@preserve train_path test_path target_name begin
        recipe = _NativeLibsvmOptions(feature_count, _NATIVE_TYPES[label_type], _NativeBytes(target_name))
        symbol = sector ? :dm_decode_sector_split :
                 (:dm_decode_libsvm_split, :dm_decode_libsvm_split_v2, :dm_decode_libsvm_split_v3)[decoder_version]
        result = ccall(_native_symbol(symbol), Ptr{Cvoid},
            (_NativeArtifact, _NativeArtifact, _NativeLibsvmOptions), train, test, recipe)
        components = _with_native_result(_native_components, result)
        width = sector ? 3 : 2
        data = SparseDatasetSplit(_sparse_dataset(components[1:width]...),
                                  _sparse_dataset(components[width+1:end]...))
        return Decoded(data, components)
    end
end


function _validate_libsvm_multilabel_options(options)
    scalar = Dict(k => v for (k, v) in options if k ∉ ("label_count", "label_index_base"))
    haskey(scalar, "label_type") && throw(UnsupportedDecoderError("invalid multilabel LIBSVM options"))
    scalar["label_type"] = "int64"
    feature_count, _, target_name = _validate_libsvm_options(scalar)
    count = get(options, "label_count", nothing)
    base = get(options, "label_index_base", nothing)
    count isa Integer && !(count isa Bool) && 1 <= count <= 9007199254740991 &&
        base isa Integer && !(base isa Bool) && base in (0, 1) ||
        throw(UnsupportedDecoderError("invalid multilabel LIBSVM class range"))
    return feature_count, Int(count), Int(base), target_name
end

function decode_libsvm_multilabel(path, options; compression="none")
    features, count, base, target = _validate_libsvm_multilabel_options(options)
    path = String(path)
    path = _archive_artifact_path(path, compression)
    GC.@preserve path target begin
        artifact = _native_artifact(path, compression)
        recipe = _NativeLibsvmMultilabelOptions(features, count, base, _NativeBytes(target))
        result = ccall(_native_symbol(:dm_decode_libsvm_multilabel), Ptr{Cvoid},
            (_NativeArtifact, _NativeLibsvmMultilabelOptions), artifact, recipe)
        components = _with_native_result(_native_components, result)
        data = MultilabelSparseDataset(_sparse_matrix(components[1]), _sparse_matrix(components[2]), base)
        return Decoded(data, components)
    end
end

function decode_svmlight_ranking(path, options; compression="none")
    base = get(options, "index_base", nothing)
    typeof(base) === Int && base in (0, 1) && get(options, "target_name", nothing) != "query_id" ||
        throw(UnsupportedDecoderError("invalid SVMLight ranking options"))
    features, label_type, target = _validate_libsvm_options(merge(options, Dict("index_base" => 1)))
    path = String(path)
    path = _archive_artifact_path(path, compression)
    GC.@preserve path target begin
        artifact = _native_artifact(path, compression)
        recipe = _NativeLibsvmOptions(features, _NATIVE_TYPES[label_type], _NativeBytes(target))
        result = ccall(_native_symbol(:dm_decode_svmlight_ranking), Ptr{Cvoid},
            (_NativeArtifact, _NativeLibsvmOptions, UInt64), artifact, recipe, base)
        components = _with_native_result(_native_components, result)
        data = RankingSparseDataset(_sparse_matrix(components[1]), components[2].values, components[3].values)
        return Decoded(data, components)
    end
end

function _sparse_label_setup(dataset, representation)
    fail(message) = throw(UnsupportedDecoderError(message))
    get(dataset, "schema_version", nothing) in (9, 10, 11, 12, 13, 14, 15) &&
        get(dataset, "modality", nothing) == "tabular" &&
        get(representation, "decoder_version", nothing) === 1 ||
        fail("sparse label joins require manifest schema 9 and decoder version 1")
    _supports_sparse_label_join() ||
        fail("sparse label joins require an updated native artifact")
    options = get(representation, "options", nothing)
    options isa AbstractDict && Set(keys(options)) == Set(["train", "test", "feature_count", "label_count"]) ||
        fail("invalid sparse label join options")
    all(key -> typeof(options[key]) === Int && 1 <= options[key] < 2^53, ("feature_count", "label_count")) ||
        fail("invalid sparse label join dimensions")
    roles = ["labels"]
    for split in ("train", "test")
        shards = options[split]
        shards isa AbstractVector && !isempty(shards) &&
            all(role -> role isa String && !isempty(role), shards) ||
            fail("each split requires ordered input roles")
        append!(roles, shards)
    end
    allunique(roles) || fail("sparse label join roles must be distinct")
    artifacts = _representation_artifacts(dataset, representation, roles)
    allunique(a["name"] for a in artifacts) || fail("sparse label join artifacts must be distinct")
    compressions = String[]
    for (i, artifact) in enumerate(artifacts)
        get(artifact, "format", nothing) == (i == 1 ? "label-assignments" : "id-sparse") ||
            fail("invalid sparse label join artifact format")
        coding = _artifact_coding(artifact, dataset["schema_version"])
        push!(compressions, coding)
    end
    return (; representation, decoder="sparse-label-join", options, artifacts, compressions)
end

function _decode_sparse_labels(setup, paths)
    paths = _archive_artifact_path.(String.(paths), setup.compressions)
    artifacts = _native_artifact.(paths, setup.compressions)
    options = setup.options
    GC.@preserve paths artifacts begin
        result = ccall(_native_symbol(:dm_decode_sparse_label_join), Ptr{Cvoid},
            (Ptr{_NativeArtifact}, Csize_t, Csize_t, UInt64, UInt64),
            pointer(artifacts), length(artifacts), length(options["train"]),
            options["feature_count"], options["label_count"])
        components = _with_native_result(_native_components, result)
        data = Dict{String,SplitData}()
        for (split, start) in (("train", 1), ("test", 4))
            data[split] = MultilabelSparseDataset(
                _sparse_matrix(components[start]), _sparse_matrix(components[start + 1]),
                0, components[start + 2].values, components[end].values)
        end
        return Decoded(DatasetSplits(["train", "test"], data), components)
    end
end

function _rds_setup(dataset, representation)
    decoder = representation["decoder"]
    workspace = decoder == "rdata"
    dataset["schema_version"] in (13, 14, 15) && get(dataset, "modality", nothing) == "tabular" &&
        get(representation, "decoder_version", nothing) === 1 ||
        throw(UnsupportedDecoderError("$decoder version 1 requires a compatible tabular manifest"))
    artifacts = _representation_artifacts(dataset, representation, ["data"])
    artifact = only(artifacts)
    get(artifact, "format", nothing) == decoder ||
        throw(UnsupportedDecoderError("$decoder requires an artifact of the same format"))
    options = get(representation, "options", nothing)
    encoded = JSON3.write(options)
    _validate_rds_options(encoded, workspace)
    return (; representation, decoder, artifacts, options, encoded,
        compression=_artifact_coding(artifact, dataset["schema_version"]))
end

function _rds_array(component)
    T = eltype(component.values)
    values = all(component.valid) ? component.values :
        Union{Missing,T}[valid ? value : missing for (value, valid) in zip(component.values, component.valid)]
    if component isa LogicalDenseMatrix
        return permutedims(reshape(values, component.columns, component.rows))
    end
    return values
end

function _decode_rds(setup, path)
    components = Tuple(_native_decode_rds(path, setup.compression, setup.encoded, setup.decoder == "rdata"))
    data = setup.options["layout"] == "table" ? _decoded_dataframe(components) :
        Dict(component.name => _rds_array(component) for component in components)
    return Decoded(data, components)
end


function _file_table_setup(dataset, representation, decoder)
    label = Dict("geo-table" => "GEO table", "xlsx" => "XLSX",
                 "parquet" => "Parquet", "sparse-arff" => "sparse ARFF")[decoder]
    minimum_schema = decoder == "sparse-arff" ? 14 : 13
    dataset["schema_version"] in minimum_schema:15 && get(dataset, "modality", nothing) == "tabular" &&
        get(representation, "decoder_version", nothing) === 1 ||
        throw(UnsupportedDecoderError("$label version 1 requires a schema $minimum_schema tabular manifest"))
    artifacts = _representation_artifacts(dataset, representation, ["data"])
    artifact = only(artifacts)
    compression = _artifact_coding(artifact, dataset["schema_version"])
    if decoder == "sparse-arff"
        get(artifact, "format", nothing) == decoder ||
            throw(UnsupportedDecoderError("sparse ARFF requires a sparse ARFF artifact"))
    elseif decoder == "geo-table"
        get(artifact, "format", nothing) == decoder && compression in ("none", "gzip") ||
            throw(UnsupportedDecoderError("GEO table requires a plain or gzip GEO table artifact"))
    else
        kind = decoder == "xlsx" ? "workbook" : "Parquet"
        get(artifact, "format", nothing) == decoder && compression == "none" ||
            throw(UnsupportedDecoderError("$label requires a direct $kind artifact"))
    end
    encoded = JSON3.write(get(representation, "options", nothing))
    _validate_file_table_options(decoder, label, encoded)
    return (; representation, decoder, artifacts, encoded, compression)
end

function _decode_file_table(setup, path)
    components = Tuple(_native_decode_file_table(setup.decoder, path, setup.encoded, setup.compression))
    data = setup.decoder == "sparse-arff" ? _sparse_dataset(components...) : _decoded_dataframe(components)
    return Decoded(data, components)
end


function _array_setup(dataset, representation, decoder)
    label = decoder == "npy" ? "NumPy" : "HDF5"
    dataset["schema_version"] in (13, 14, 15) && get(dataset, "modality", nothing) == "array" &&
        get(representation, "decoder_version", nothing) === 1 ||
        throw(UnsupportedDecoderError("$label version 1 requires a schema 13 array manifest"))
    options = get(representation, "options", nothing)
    encoded = JSON3.write(options)
    if decoder == "hdf5"
        _validate_hdf5_options(encoded)
        artifacts = _representation_artifacts(dataset, representation, ("data",))
        artifact = only(artifacts)
        get(artifact, "format", nothing) == "hdf5" && _artifact_coding(artifact, dataset["schema_version"]) == "none" ||
            throw(UnsupportedDecoderError("HDF5 requires a direct HDF5 artifact"))
        return (; representation, decoder, artifacts, encoded)
    end
    _validate_npy_options(encoded)
    roles = String.(options["components"])
    artifacts = _representation_artifacts(dataset, representation, roles)
    all(artifact -> get(artifact, "format", nothing) == "npy", artifacts) ||
        throw(UnsupportedDecoderError("NumPy inputs require NPY artifacts"))
    compressions = [_artifact_coding(artifact, dataset["schema_version"]) for artifact in artifacts]
    return (; representation, decoder, artifacts, encoded, compressions)
end

function _decode_arrays(setup, paths, hash)
    components, digest = if setup.decoder == "hdf5"
        _native_decode_hdf5(only(paths), setup.encoded, hash)
    else
        _native_decode_npy(paths, setup.compressions, setup.encoded, hash)
    end
    data = Dict(component.name => _native_array(component) for component in components)
    return Decoded(data, components), digest
end

_native_array(component::LogicalVector) = component.values
_native_array(component::LogicalDenseMatrix) = _rds_array(component)
function _native_array(component::LogicalDenseArray)
    dimensions = reverse(component.shape)
    return permutedims(reshape(component.values, dimensions), reverse(1:length(dimensions)))
end
