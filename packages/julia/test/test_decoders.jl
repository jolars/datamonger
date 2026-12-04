@testset "shared decoder conformance" begin
    document = read_json("conformance", "cases.json")
    @test document["schema_version"] == 1
    @test document["canonical_form"] == 1
    for case in document["cases"]
        recipe = case["recipe"]
        decoded = if case["decoder"] == "delimited-text"
            Datamonger.decode_delimited(
                joinpath(FIXTURES, "conformance", case["input"]),
                recipe,
            )
        elseif case["decoder"] == "libsvm"
            Datamonger.decode_libsvm(
                joinpath(FIXTURES, "conformance", case["input"]),
                recipe,
            )
        else
            Datamonger.decode_libsvm_split(
                joinpath(FIXTURES, "conformance", case["input"]["train"]),
                joinpath(FIXTURES, "conformance", case["input"]["test"]),
                recipe,
            )
        end
        @test Datamonger.canonical_sha256(decoded.components) ==
              case["expected_sha256"]
    end
end

@testset "declared artifact compression" begin
    cases = read_json("conformance", "cases.json")["cases"]
    for compression in ("gzip", "bzip2")
        for case_index in (1, 3)
            case = cases[case_index]
            source = read(joinpath(FIXTURES, "conformance", case["input"]))
            encoded = compressed_bytes(source, compression)
            path = write_bytes(encoded)
            decoded = case["decoder"] == "delimited-text" ?
                      Datamonger.decode_delimited(path, case["recipe"]; compression) :
                      Datamonger.decode_libsvm(path, case["recipe"]; compression)
            @test Datamonger.canonical_sha256(decoded.components) ==
                  case["expected_sha256"]
            rm(path)

            truncated = write_bytes(encoded[1:end-1])
            if case["decoder"] == "delimited-text"
                @test_throws DecodeError Datamonger.decode_delimited(
                    truncated,
                    case["recipe"];
                    compression,
                )
            else
                @test_throws DecodeError Datamonger.decode_libsvm(
                    truncated,
                    case["recipe"];
                    compression,
                )
            end
            rm(truncated)
        end
    end
end

@testset "malformed decoder inputs" begin
    for case in read_json("conformance", "malformed.json")["cases"]
        recipe = case["recipe"]
        run = if case["decoder"] == "delimited-text"
            () -> Datamonger.decode_delimited(
                joinpath(FIXTURES, "conformance", case["input"]),
                recipe,
            )
        elseif case["decoder"] == "libsvm"
            () -> Datamonger.decode_libsvm(
                joinpath(FIXTURES, "conformance", case["input"]),
                recipe,
            )
        else
            () -> Datamonger.decode_libsvm_split(
                joinpath(FIXTURES, "conformance", case["input"]["train"]),
                joinpath(FIXTURES, "conformance", case["input"]["test"]),
                recipe,
            )
        end
        @test_throws DecodeError run()
    end

    cases = read_json("conformance", "cases.json")["cases"]
    csv_recipe = deepcopy(cases[1]["recipe"])
    csv_recipe["columns"] = Any[Dict("name" => "x", "type" => "string")]
    svm_recipe = cases[3]["recipe"]
    for case in read_json("conformance", "fuzz-regressions.json")["cases"]
        path = write_bytes(hex2bytes(case["input_hex"]))
        run = case["decoder"] == "delimited-text" ?
              () -> Datamonger.decode_delimited(path, csv_recipe) :
              () -> Datamonger.decode_libsvm(path, svm_recipe)
        @test_throws DecodeError run()
        rm(path)
    end
end

@testset "strict decoder details" begin
    cases = read_json("conformance", "cases.json")["cases"]
    recipe = deepcopy(cases[1]["recipe"])
    recipe["columns"] = Any[Dict("name" => "x", "type" => "float64")]
    for value in [" 1", "+1", "NaN", "1e999"]
        path = write_bytes(Vector{UInt8}(codeunits("x\n$value\n")))
        @test_throws DecodeError Datamonger.decode_delimited(path, recipe)
        rm(path)
    end

    recipe["columns"] = Any[Dict("name" => "x", "type" => "int64")]
    path = write_bytes(Vector{UInt8}(codeunits(
        "x\r\n9223372036854775807\r\n-9223372036854775808",
    )))
    decoded = Datamonger.decode_delimited(path, recipe)
    @test decoded.data.x == Int64[typemax(Int64), typemin(Int64)]
    rm(path)

    svm_recipe = cases[3]["recipe"]
    for body in [
        "\n",
        "+1 1:0\n",
        "+1 1:1 1:2\n",
        "+1 2:1 1:2\n",
        "+1 5:1\n",
        "+1 01:1\n",
        "+1 qid:1 1:1\n",
        "+1 1:1 # comment\n",
        "+01 1:1\n",
        " +1 1:1\n",
    ]
        path = write_bytes(Vector{UInt8}(codeunits(body)))
        @test_throws DecodeError Datamonger.decode_libsvm(path, svm_recipe)
        rm(path)
    end

    wide_recipe = deepcopy(svm_recipe)
    wide_recipe["feature_count"] = 2_147_483_648
    empty = write_bytes(UInt8[])
    wide = Datamonger.decode_libsvm(empty, wide_recipe)
    @test wide.data.features isa CSRMatrix
    @test size(wide.data.features) == (0, 2_147_483_648)
    @test nnz(wide.data.features) == 0
    rm(empty)

    invalid_recipe = deepcopy(svm_recipe)
    invalid_recipe["index_base"] = true
    @test_throws UnsupportedDecoderError Datamonger.decode_libsvm(
        joinpath(FIXTURES, "conformance", cases[3]["input"]),
        invalid_recipe,
    )
end

@testset "LIBSVM v2 zero normalization" begin
    recipe = read_json("conformance", "cases.json")["cases"][3]["recipe"]
    mktempdir() do directory
        explicit = joinpath(directory, "explicit.libsvm")
        implicit = joinpath(directory, "implicit.libsvm")
        write(explicit, "1 1:-0.0 2:2 3:1e-9999\n-1 1:0\n")
        write(implicit, "1 2:2\n-1\n")
        expected = Datamonger.decode_libsvm(implicit, recipe)
        actual = Datamonger.decode_libsvm(explicit, recipe; decoder_version=2)
        @test Datamonger.canonical_sha256(actual.components) == Datamonger.canonical_sha256(expected.components)
        @test_throws Datamonger.DecodeError Datamonger.decode_libsvm(explicit, recipe)
        actual_split = Datamonger.decode_libsvm_split(explicit, explicit, recipe; decoder_version=2)
        expected_split = Datamonger.decode_libsvm_split(implicit, implicit, recipe)
        @test Datamonger.canonical_sha256(actual_split.components) == Datamonger.canonical_sha256(expected_split.components)
        for fields in ("1:0 1:2", "2:0 1:1", "0:0")
            write(explicit, "1 $fields\n")
            @test_throws Datamonger.DecodeError Datamonger.decode_libsvm(explicit, recipe; decoder_version=2)
        end
    end
end

@testset "LIBSVM v2 shared canonical digest" begin
    case = read_json("conformance", "libsvm-v2.json")
    mktemp() do path, io
        write(io, case["input"])
        close(io)
        decoded = Datamonger.decode_libsvm(path, case["recipe"]; decoder_version=2)
        @test Datamonger.canonical_sha256(decoded.components) == case["expected_sha256"]
    end
end

@testset "LIBSVM v2 native capability" begin
    @test Datamonger._supports_libsvm_v2()
    dataset = read_json("conformance", "named-splits.json")["cases"][1]["manifest"]
    dataset["schema_version"] = 5
    dataset["representation"]["options"]["splits"][1]["decoder_version"] = 2
    setup = Datamonger._validate_representation(dataset)
    @test setup.children[1].representation["decoder_version"] == 2
end

@testset "LIBSVM v3 grammar and native capability" begin
    dataset = read_json("conformance", "named-splits.json")["cases"][1]["manifest"]
    dataset["representation"]["options"]["splits"][1]["decoder_version"] = 3
    dataset["schema_version"] = 12
    @test_throws UnsupportedDecoderError Datamonger._validate_representation(dataset)
    dataset["schema_version"] = 13
    if get(ENV, "DM_REQUIRE_LIBSVM_V3", "") != "true" && !Datamonger._supports_libsvm_v3()
        @test_throws UnsupportedDecoderError Datamonger._validate_representation(dataset)
    else
        setup = Datamonger._validate_representation(dataset)
        @test setup.children[1].representation["decoder_version"] == 3
        case = read_json("conformance", "libsvm-v3.json")
        strict = joinpath(FIXTURES, "conformance", "artifacts", "small.libsvm")
        mktemp() do path, io
            write(io, case["input"])
            close(io)
            actual = Datamonger.decode_libsvm(path, case["recipe"]; decoder_version=3)
            @test Datamonger.canonical_sha256(actual.components) == case["expected_sha256"]
            actual_split = Datamonger.decode_libsvm_split(path, strict, case["recipe"]; decoder_version=3)
            expected_split = Datamonger.decode_libsvm_split(strict, strict, case["recipe"])
            @test Datamonger.canonical_sha256(actual_split.components) ==
                Datamonger.canonical_sha256(expected_split.components)
        end
    end
end


@testset "Original Sector records" begin
    if get(ENV, "DM_REQUIRE_LIBSVM_V3", "") != "true" && !Datamonger._supports_sector()
        @test_skip Datamonger._supports_sector()
    else
        case = read_json("conformance", "libsvm-sector.json")
        mktempdir() do directory
            train = joinpath(directory, "train")
            test = joinpath(directory, "test")
            write(train, case["input"])
            write(test, case["test_input"])
            actual = Datamonger.decode_libsvm(train, case["recipe"]; decoder_version=3)
            @test actual.data.metadata == [7, -9, typemax(Int64)]
            @test actual.data.response == [1, -1, 2]
            @test Datamonger.canonical_sha256(actual.components) == case["expected_sha256"]
            split = Datamonger.decode_libsvm_split(train, test, case["recipe"]; decoder_version=3)
            @test split.data.train.metadata == actual.data.metadata
            @test split.data.test.metadata == [42]
            @test Datamonger.canonical_sha256(split.components) == case["expected_split_sha256"]
        end
    end
end

@testset "Multilabel LIBSVM indicators" begin
    recipe = Dict{String,Any}("index_base" => 1, "feature_count" => 3,
        "duplicate_features" => "error", "row_order" => "source",
        "label_count" => 4, "label_index_base" => 0, "target_name" => "response")
    mktemp() do path, io
        write(io, "2,0 1:0 3:2\n 2:4\n1")
        close(io)
        data = Datamonger.decode_libsvm_multilabel(path, recipe).data
        @test data isa MultilabelSparseDataset
        @test data.label_index_base == 0
        @test Matrix(data.response) == [1 0 1 0; 0 0 0 0; 0 1 0 0]
    end
end
