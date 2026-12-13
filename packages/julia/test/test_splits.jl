function seed_split_case(case, cache_dir, compression="none")
    dataset = deepcopy(case["manifest"])
    directory = joinpath(cache_dir, "objects", "sha256")
    mkpath(directory)
    for artifact in dataset["artifacts"]
        bytes = read(joinpath(FIXTURES, "conformance", case["artifact_paths"][artifact["name"]]))
        if compression != "none"
            bytes = compressed_bytes(bytes, compression)
            artifact["compression"] = compression
        end
        artifact["size"] = length(bytes)
        artifact["sha256"] = bytes2hex(sha256(bytes))
        write(joinpath(directory, artifact["sha256"]), bytes)
    end
    index = Dict("schema_version" => dataset["schema_version"], "release" => "named-splits-test",
                 "datasets" => [dataset], "defaults" => Any[])
    return reseal_index(index, cache_dir)
end

@testset "headerless delimited public fetch" begin
    case = read_json("conformance", "headerless-delimited.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir, "bzip2")
        reference = "conformance:headerless-delimited@1"
        if get(ENV, "DM_REQUIRE_DELIMITED_V3", "") != "true" && !Datamonger._supports_delimited_v3()
            @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
            return
        end
        result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
        table = result.data
        @test names(table) == ["measurement", "count", "label", "enabled"]
        @test Tuple(table[1, :]) == (1.5, 1, "alpha", true)
        @test eltype(table.count) == Union{Missing,Int64}
        @test ismissing(table[2, :count])
        @test result.info.canonical_digest == case["manifest"]["representation"]["expect"]["verification"][1]["digest"]
    end
end

@testset "literal tabs preserve the EURLEX57K record fields" begin
    case = read_json("conformance", "literal-tabs.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir, "bzip2")
        fetch() = fetch_data("conformance:literal-tabs@1"; registry, cache_dir, offline=true, return_info=true)
        if get(ENV, "DM_REQUIRE_DELIMITED_V4", "") != "true" && !Datamonger._supports_delimited_v4()
            @test_throws UnsupportedDecoderError fetch()
        else
            result = fetch()
            @test result.data.document_id == ["32001R0001", "32019L0002"]
            @test result.data.labels == ["12 34", ""]
            @test result.data.text == ["\"Rules\" apply to café owners.", "Keep \"\" and an unmatched \"."]
            @test result.info.canonical_digest == case["manifest"]["representation"]["expect"]["verification"][1]["digest"]
        end
    end
end

@testset "provider-named splits" begin
    document = read_json("conformance", "named-splits.json")
    for case in document["cases"], compression in ("none", "gzip", "bzip2")
        @testset "$(case["id"]) $compression" begin
            cache_dir = mktempdir()
            registry = seed_split_case(case, cache_dir, compression)
            result = fetch_data("conformance:$(case["id"])@1";
                registry, cache_dir, offline=true, return_info=true)
            @test result.data isa DatasetSplits
            @test collect(keys(result.data)) == [s["name"] for s in case["expected_splits"]]
            @test [first(pair) for pair in result.data] == collect(keys(result.data))
            first_name = first(keys(result.data))
            @test get(result.data, first_name, nothing) === result.data[first_name]
            @test get(result.data, "missing split", nothing) === nothing
            @test get(() -> nothing, result.data, "missing split") === nothing
            @test result.info.verification == :decoded
            @test Set(keys(result.info.artifact_digests)) == Set(keys(case["artifact_paths"]))
            unchecked = fetch_data("conformance:$(case["id"])@1";
                registry, cache_dir, offline=true, verify_decoded=false, return_info=true)
            @test collect(keys(unchecked.data)) == collect(keys(result.data))
            @test unchecked.info.verification == :artifact
            @test isnothing(unchecked.info.canonical_digest)
            @test result.info.canonical_digest == bytes2hex(sha256(hex2bytes(case["expected_hex"])))
            for expected in case["expected_splits"]
                split = result.data[expected["name"]]
                if expected["kind"] == "sparse"
                    @test split isa SparseDataset
                    @test Matrix(split.features) == reduce(vcat, permutedims.(expected["features"]))
                    @test split.response == expected["response"]
                else
                    @test split isa DataFrame
                    @test names(split) == expected["columns"]
                    for column in names(split)
                        @test split[!, column] == expected["values"][column]
                    end
                end
            end
            setup = Datamonger._validate_representation(case["manifest"])
            paths = [joinpath(FIXTURES, "conformance", case["artifact_paths"][a["name"]])
                     for a in case["manifest"]["artifacts"]]
            decoded = Datamonger._decode_setup(setup, paths)
            @test bytes2hex(Datamonger.canonical_bytes(decoded.components)) == case["expected_hex"]
        end
    end
    for invalid in document["invalid"]
        @testset "$(invalid["id"])" begin
            case = deepcopy(document["cases"][1])
            case["manifest"]["representation"] = invalid["representation"]
            cache_dir = mktempdir()
            registry = seed_split_case(case, cache_dir)
            @test_throws UnsupportedDecoderError fetch_data("conformance:three-provider-splits@1";
                registry, cache_dir, offline=true)
        end
    end
    for mutation in ("order", "membership")
        case = deepcopy(document["cases"][1])
        representation = case["manifest"]["representation"]
        if mutation == "order"
            reverse!(representation["options"]["splits"])
        else
            representation["inputs"]["validation"] = representation["inputs"]["train"]
        end
        cache_dir = mktempdir()
        registry = seed_split_case(case, cache_dir)
        @test_throws DecodedIntegrityError fetch_data("conformance:three-provider-splits@1";
            registry, cache_dir, offline=true)
    end
end

@testset "Multilabel public fetch" begin
    case = read_json("conformance", "libsvm-multilabel.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir, "bzip2")
        result = fetch_data("conformance:multilabel@1"; registry, cache_dir, offline=true, return_info=true)
        @test collect(keys(result.data)) == ["train", "test"]
        @test Matrix(result.data["test"].response) == [0 0 1 0]
        @test result.info.canonical_digest == bytes2hex(sha256(hex2bytes(case["expected_hex"])))
    end
end

@testset "Ranking public fetch" begin
    if Datamonger._supports_svmlight_ranking()
        case = read_json("conformance", "svmlight-ranking.json")
        mktempdir() do cache_dir
            registry = seed_split_case(case, cache_dir, "gzip")
            result = fetch_data("conformance:ranking@1"; registry, cache_dir, offline=true, return_info=true)
            @test collect(keys(result.data)) == ["train", "test"]
            train = result.data["train"]
            @test train isa RankingSparseDataset
            @test train.query_id == [7, typemax(Int64), 7]
            @test train.response == [1, 0, 2]
            @test Matrix(train.features) == [2 0; 0 0; 0 -3]
            @test result.info.canonical_digest == only(case["manifest"]["representation"]["expect"]["verification"])["digest"]
        end
    else
        @test_skip Datamonger._supports_svmlight_ranking()
    end
end

@testset "Sparse label join public fetch" begin
    if get(ENV, "DM_REQUIRE_SPARSE_LABEL_JOIN", "") == "true" ||
            Datamonger._supports_sparse_label_join()
        case = read_json("conformance", "sparse-label-join.json")
        mktempdir() do cache_dir
            registry = seed_split_case(case, cache_dir, "gzip")
            result = fetch_data("conformance:sparse-label-join@1"; registry, cache_dir,
                                offline=true, return_info=true)
            @test collect(keys(result.data)) == ["train", "test"]
            train, test = result.data["train"], result.data["test"]
            @test train.document_id == [20, 10]
            @test test.document_id == [30]
            @test train.label_codes == test.label_codes == ["A", "Z"]
            @test Matrix(train.features) == [0 0.125 0 0; 0.5 0 0 0]
            @test Matrix(train.response) == [0 1; 1 1]
            @test Matrix(test.response) == [1 0]
            @test result.info.verification == :decoded
        end
    else
        @test_skip Datamonger._supports_sparse_label_join()
    end
end

@testset "XZ public fetch" begin
    case = read_json("conformance", "xz-artifact.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir)
        reference = "conformance:xz-libsvm@1"
        if get(ENV, "DM_REQUIRE_XZ", "") != "true" && !Datamonger._supports_xz_artifacts()
            @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
            return
        end
        result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
        @test Matrix(result.data.features) == [1.5 0 0 -2; 0 3 0 0]
        @test result.data.response == [1, -1]
        @test result.info.canonical_digest == only(case["manifest"]["representation"]["expect"]["verification"])["digest"]
    end
end

@testset "ZIP member public fetch" begin
    case = read_json("conformance", "zip-members.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir)
        reference = "conformance:three-provider-splits@1"
        if get(ENV, "DM_REQUIRE_ZIP_MEMBERS", "") != "true" && !Datamonger._supports_zip_members()
            @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
            return
        end
        result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
        @test result.info.canonical_digest == bytes2hex(sha256(hex2bytes(case["expected_hex"])))
    end
end

@testset "Named row ranges from one ZIP member" begin
    if get(ENV, "DM_REQUIRE_ZIP_MEMBERS", "") == "true" || Datamonger._supports_zip_members()
        case = read_json("conformance", "row-range-splits.json")
        mktempdir() do cache_dir
            registry = seed_split_case(case, cache_dir)
            reference = "conformance:row-range-splits@1"
            result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
            @test collect(keys(result.data)) == ["Test / ~", "train", "empty"]
            @test result.data["Test / ~"].count == [3, 4, 5]
            @test ismissing(result.data["train"].count[2])
            @test size(result.data["empty"]) == (0, 4)
            @test Set(keys(result.info.artifact_digests)) == Set(["data"])
            representation = case["manifest"]["representation"]
            @test result.info.canonical_digest == only(representation["expect"]["verification"])["digest"]

            representation["options"]["splits"][1]["stop"] = 6
            registry = seed_split_case(case, cache_dir)
            @test_throws DecodeError fetch_data(reference; registry, cache_dir,
                                                offline=true, verify_decoded=false)
        end
    else
        @test_skip Datamonger._supports_zip_members()
    end
end

@testset "Named row ranges from one LIBSVM file" begin
    case = read_json("conformance", "sparse-row-range-splits.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir)
        reference = "conformance:sparse-row-range-splits@1"
        result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
        @test collect(keys(result.data)) == ["test/~", "train", "empty"]
        @test Matrix(result.data["train"].features) == [1.5 0 0 -2; 0 3 0 0]
        @test result.data["test/~"].response == [-1]
        @test size(result.data["empty"].features) == (0, 4)
        representation = case["manifest"]["representation"]
        @test result.info.canonical_digest == only(representation["expect"]["verification"])["digest"]
    end
end

@testset "RDS fetch verifies tables and named arrays" begin
    for decoder in ("rds", "rdata"), case in read_json("conformance", "$decoder.json")["cases"]
        mktempdir() do cache_dir
            registry = seed_split_case(case, cache_dir, "gzip")
            name = case["manifest"]["name"]
            reference = "conformance:$name@1"
            workspace = decoder == "rdata"
            require = workspace ? "DM_REQUIRE_RDATA" : "DM_REQUIRE_RDS"
            if get(ENV, require, "") != "true" && !Datamonger._supports_rds(workspace)
                @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
                return
            end
            result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
            @test result.info.canonical_digest == case["manifest"]["representation"]["expect"]["verification"][1]["digest"]
            if endswith(name, "-table")
                @test result.data isa DataFrame
                @test ismissing(result.data.score[1])
                @test isnan(result.data.score[2])
            else
                @test isequal(result.data["X"], [1 3 missing; 2 4 6])
                @test result.data["columns"] == ["a", "b", "c"]
            end
        end
    end
end


@testset "All-missing RDS arrays retain their decoded element type" begin
    component = Datamonger.LogicalDenseMatrix("x", "float64", 1, 2, [0.0, 0.0], [false, false])
    matrix = Datamonger._rds_array(component)
    @test eltype(matrix) == Union{Missing,Float64}
    matrix[1, 2] = 4.5
    @test isequal(matrix, [missing 4.5])
end

@testset "XLSX fetch verifies workbook contents" begin
    case = read_json("conformance", "xlsx.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir, "none")
        reference = "conformance:xlsx-table@1"
        if get(ENV, "DM_REQUIRE_XLSX", "") != "true" && !Datamonger._supports_xlsx()
            @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
            return
        end
        result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
        expected = case["manifest"]["representation"]["expect"]["verification"][1]["digest"]
        @test result.info.canonical_digest == expected
        @test result.data isa DataFrame
        @test isequal(result.data.label, ["  zero&one ", missing, "123", ""])
        @test result.data.date[1] == "1904-01-02T12:00:00"
    end
end

@testset "Parquet fetch preserves typed columns and verifies their digest" begin
    case = read_json("conformance", "parquet.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir, "none")
        reference = "conformance:parquet-table@1"
        if get(ENV, "DM_REQUIRE_PARQUET", "") != "true" && !Datamonger._supports_parquet()
            @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
            return
        end
        result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
        expected = case["manifest"]["representation"]["expect"]["verification"][1]["digest"]
        @test result.info.canonical_digest == expected
        @test result.data isa DataFrame
        @test isequal(result.data.label, ["é", missing, "", "  text "])
        @test isequal(result.data.count, [Int64(9007199254740993), missing, typemin(Int64), Int64(0)])
        @test result.data.enabled == [true, false, true, false]
        @test isequal(result.data.reading, [missing, NaN, 3.125, -1.0])
    end
end

@testset "Sparse ARFF fetch verifies features and the numeric target" begin
    case = read_json("conformance", "sparse-arff.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir, "gzip")
        reference = "conformance:sparse-arff-regression@1"
        if get(ENV, "DM_REQUIRE_SPARSE_ARFF", "") != "true" && !Datamonger._supports_file_table("sparse-arff")
            @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
            return
        end
        result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
        expected = only(case["manifest"]["representation"]["expect"]["verification"])["digest"]
        @test result.info.canonical_digest == expected
        @test result.data isa SparseDataset
        @test nnz(result.data.features) == 3
        @test Matrix(result.data.features) == [2 0 -0.5; 0 0 0; 0 3 0]
        @test result.data.response == [1.25, 0, -2]
    end
end

@testset "Task column selections preserve the full decoded matrix" begin
    case = read_json("conformance", "task-feature-columns.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir)
        reference = "conformance:small_libsvm@1"
        info = data_info(reference; registry, cache_dir, offline=true)
        result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)

        @test info.tasks == case["manifest"]["tasks"]
        expected = only(case["manifest"]["representation"]["expect"]["verification"])
        @test result.info.canonical_digest == expected["digest"]
        @test size(result.data.features) == (2, 4)
        columns = Int.(only(info.tasks)["features"]["columns"])
        predictors = reduce(vcat, permutedims.(case["expected_predictors"]))
        @test Matrix(result.data.features[:, columns]) == predictors
    end
end

@testset "TAR named member public fetch" begin
    for case in read_json("conformance", "tar-members.json")["cases"]
        mktempdir() do cache_dir
            registry = seed_split_case(case, cache_dir)
            reference = "conformance:$(case["id"])@1"
            if get(ENV, "DM_REQUIRE_TAR_MEMBERS", "") != "true" && !Datamonger._supports_tar_members()
                @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
                return
            end
            result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
            @test result.info.canonical_digest ==
                only(case["manifest"]["representation"]["expect"]["verification"])["digest"]
        end
    end
end

@testset "NumPy image arrays preserve coordinates and IDs" begin
    for case in read_json("conformance", "npy.json")["cases"]
        mktempdir() do cache_dir
            name = case["manifest"]["name"]
            registry = seed_split_case(case, cache_dir, "gzip")
            reference = "conformance:$name@1"
            if get(ENV, "DM_REQUIRE_NPY", "") != "true" && !Datamonger._supports_npy()
                @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
                return
            end
            result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
            @test result.info.canonical_form == 2
            @test result.info.canonical_digest == case["manifest"]["representation"]["expect"]["verification"][1]["digest"]
            data = result.data
            if name == "sidd-arrays"
                @test size(data["noisy"]) == (2, 4, 5, 3)
                @test eltype(data["noisy"]) == UInt8
                @test data["noisy"][2, 3, 4, 1] == 99
                @test data["reference"][2, 3, 4, 1] == 219
                @test data["pair_ids"] == [101, typemax(Int64)]
            else
                @test data["frame_ids"] == [107, 109, 112, 119]
                @test size(data["frames"]) == (4, 2, 5, 3)
                index = findfirst(==(only(data["evaluation_frame_id"])), data["frame_ids"])
                @test index == 3
                @test data["frames"][index, 2, 4, 1] == 84
                @test data["evaluation_mask"] == Bool[0 0 1 1 0; 1 0 0 0 0]
            end
            artifact_only = fetch_data(reference; registry, cache_dir, offline=true,
                return_info=true, verify_decoded=false)
            @test artifact_only.info.canonical_digest === nothing
        end
    end
end

@testset "HDF5 arrays preserve axes, types, and values" begin
    case = only(read_json("conformance", "hdf5.json")["cases"])
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir)
        reference = "conformance:hdf5-arrays@1"
        if get(ENV, "DM_REQUIRE_HDF5", "") != "true" && !Datamonger._supports_hdf5()
            @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
            return
        end
        result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
        @test result.info.canonical_form == 2
        @test result.info.canonical_digest ==
            only(case["manifest"]["representation"]["expect"]["verification"])["digest"]
        data = result.data
        @test size(data["frames"]) == (2, 3, 4)
        @test data["frames"][2, 3, 4] === 5.75
        @test isnan(data["frames"][1, 2, 2])
        @test data["ids"] == Int64[0, 9007199254740993, typemax(Int64)]
        @test data["offsets"] == Int64[-32768 -1 0; 1 4 32767]
        @test data["mask"] == Bool[false, true, true]
        @test data["pixels"][1, 2] === UInt8(255)
        @test size(data["empty"]) == (2, 0, 3)
        @test data["filled"] == [1.5, -0.0, -3.25, -3.25, -3.25]
        artifact_only = fetch_data(reference; registry, cache_dir, offline=true,
            return_info=true, verify_decoded=false)
        @test artifact_only.info.canonical_digest === nothing
    end
end

@testset "GEO tables fetch from gzip and match their canonical digest" begin
    for case in read_json("conformance", "geo-table.json")["cases"]
        mktempdir() do cache_dir
            registry = seed_split_case(case, cache_dir, "gzip")
            reference = "conformance:$(case["manifest"]["name"])@1"
            if get(ENV, "DM_REQUIRE_GEO_TABLE", "") != "true" &&
                    !Datamonger._supports_file_table("geo-table")
                @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
                return
            end
            result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
            expected = only(case["manifest"]["representation"]["expect"]["verification"])["digest"]
            @test result.data isa DataFrame
            @test result.info.canonical_digest == expected
        end
    end
end

@testset "dense integer splits public fetch" begin
    case = read_json("conformance", "dense-text-splits.json")
    mktempdir() do cache_dir
        registry = seed_split_case(case, cache_dir, "gzip")
        fetch() = fetch_data("conformance:dense-text-splits@1";
                             registry, cache_dir, offline=true, return_info=true)
        if get(ENV, "DM_REQUIRE_DENSE_TEXT_SPLITS", "") != "true" &&
           !Datamonger._supports_dense_text_splits()
            @test_throws UnsupportedDecoderError fetch()
            return
        end
        result = fetch()
        @test collect(keys(result.data)) == ["train/~", "test"]
        @test result.data["train/~"].features == [0 7; -2 3]
        @test result.data["train/~"].response == [1, -1]
        @test result.data["test"].features == [5 6]
        @test isnothing(result.data["test"].response)
        @test result.info.canonical_digest == case["manifest"]["representation"]["expect"]["verification"][1]["digest"]
    end
end
