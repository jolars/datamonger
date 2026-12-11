_split_component_name(split, component) = join(
    (replace(s, "~" => "~0", "/" => "~1") for s in (split, component)), "/")

function _split_recipes(representation)
    fail(message) = throw(UnsupportedDecoderError(message))
    get(representation, "decoder_version", nothing) === 1 || fail("unsupported named-splits version")
    options = get(representation, "options", nothing)
    options isa AbstractDict && Set(keys(options)) == Set(["splits"]) ||
        fail("named-splits options must contain exactly splits")
    splits = options["splits"]
    splits isa AbstractVector && !isempty(splits) || fail("splits must be a nonempty array")
    names = String[]
    for split in splits
        split isa AbstractDict && Set(keys(split)) == Set(["name", "decoder", "decoder_version", "options"]) ||
            fail("invalid split recipe fields")
        name = split["name"]
        name isa String && !isempty(name) && !(name in names) ||
            fail("split names must be nonempty and unique")
        push!(names, name)
        versions = split["decoder"] == "delimited-text" ? (1, 2, 3, 4) : (1, 2, 3)
        typeof(split["decoder_version"]) === Int && split["decoder_version"] in versions && split["decoder"] in ("delimited-text", "libsvm", "libsvm-multilabel", "svmlight-ranking") &&
            split["options"] isa AbstractDict || fail("unsupported split decoder recipe")
    end
    inputs = get(representation, "inputs", nothing)
    inputs isa AbstractDict && Set(keys(inputs)) == Set(names) ||
        fail("input names must match the declared split names")
    return splits
end

_rename_component(c::LogicalVector, name) = LogicalVector(name, c.logical_type, c.values, c.valid)
_rename_component(c::LogicalSparseMatrix, name) = LogicalSparseMatrix(
    name, c.rows, c.columns, c.row_offsets, c.column_indices, c.values)

function _decode_setup(setup, paths)
    if setup.decoder == "named-splits"
        hasproperty(setup, :ranges) && return _decode_row_splits(setup, paths[1])
        names = String[]
        data = Dict{String,Union{DataFrame,SparseDataset,MultilabelSparseDataset,RankingSparseDataset}}()
        components = LogicalComponent[]
        for (i, child_setup) in enumerate(setup.children)
            child = _decode_setup(child_setup, paths[i:i])
            name = setup.options["splits"][i]["name"]
            push!(names, name)
            data[name] = child.data
            append!(components, [_rename_component(c, _split_component_name(name, c.name)) for c in child.components])
        end
        return Decoded(DatasetSplits(names, data), Tuple(components))
    elseif setup.decoder in ("xlsx", "parquet", "geo-table", "sparse-arff")
        return _decode_file_table(setup, paths[1])
    elseif setup.decoder in ("rds", "rdata")
        return _decode_rds(setup, paths[1])
    elseif setup.decoder == "sparse-label-join"
        return _decode_sparse_labels(setup, paths)
    elseif setup.decoder in ("graph-tables", "hif", "ahorn")
        return _decode_graph(setup, paths)
    elseif setup.decoder == "delimited-text"
        return decode_delimited(paths[1], setup.options; compression=setup.compressions[1],
                                decoder_version=setup.representation["decoder_version"])
    elseif setup.decoder == "svmlight-ranking"
        return decode_svmlight_ranking(paths[1], setup.options; compression=setup.compressions[1])
    elseif setup.decoder == "libsvm-multilabel"
        return decode_libsvm_multilabel(paths[1], setup.options; compression=setup.compressions[1])
    elseif setup.decoder == "libsvm"
        return decode_libsvm(paths[1], setup.options; compression=setup.compressions[1], decoder_version=setup.representation["decoder_version"])
    end
    return decode_libsvm_split(paths[1], paths[2], setup.options;
        train_compression=setup.compressions[1], test_compression=setup.compressions[2], decoder_version=setup.representation["decoder_version"])
end


function _row_split_recipe(representation, schema_version)
    fail(message) = throw(UnsupportedDecoderError(message))
    schema_version in (12, 13, 14, 15) || fail("named-splits version 2 requires manifest schema 12")
    options = get(representation, "options", nothing)
    options isa AbstractDict && Set(keys(options)) == Set(["table", "splits"]) ||
        fail("named-splits version 2 requires table and splits options")
    table = options["table"]
    table isa AbstractDict && Set(keys(table)) == Set(["decoder", "decoder_version", "options"]) &&
        table["decoder"] == "delimited-text" ||
        fail("named-splits version 2 requires a delimited-text table recipe")
    ranges = options["splits"]
    ranges isa AbstractVector && !isempty(ranges) || fail("splits must be a nonempty array")
    names = Set{String}()
    for split in ranges
        split isa AbstractDict && Set(keys(split)) == Set(["name", "start", "stop"]) ||
            fail("invalid row range fields")
        name, start, stop = split["name"], split["start"], split["stop"]
        name isa String && !isempty(name) && !(name in names) ||
            fail("split names must be nonempty and unique")
        all(bound -> bound isa Real && !(bound isa Bool) &&
                     0 <= bound <= 9007199254740991 && isinteger(bound), (start, stop)) &&
            start <= stop || fail("invalid row range for split '$name'")
        push!(names, name)
    end
    return merge(table, Dict("inputs" => get(representation, "inputs", nothing))), ranges
end

function _decode_row_splits(setup, path)
    table = setup.table
    columns = _decode_delimited_components(
        path, table.options, table.compressions[1], table.representation["decoder_version"])
    row_count = length(columns[1].valid)
    for split in setup.ranges
        split["stop"] <= row_count ||
            throw(DecodeError("row range exceeds table for split '$(split["name"])'"))
    end
    names = String[]
    data = Dict{String,Union{DataFrame,SparseDataset,MultilabelSparseDataset,RankingSparseDataset}}()
    components = LogicalComponent[]
    for split in setup.ranges
        name = split["name"]
        rows = (Int(split["start"]) + 1):Int(split["stop"])
        selected = map(columns) do column
            LogicalVector(column.name, column.logical_type, view(column.values, rows),
                          view(column.valid, rows))
        end
        push!(names, name)
        data[name] = _decoded_dataframe(selected)
        append!(components, [_rename_component(c, _split_component_name(name, c.name)) for c in selected])
    end
    return Decoded(DatasetSplits(names, data), Tuple(components))
end
