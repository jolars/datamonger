@testset "dataset references" begin
    cache_dir = mktempdir()
    seeded = seed_conformance_cache(cache_dir)
    index = seeded.index
    curated = copy(index["datasets"][1])
    curated["source"] = "datamonger"
    push!(index["datasets"], curated, merge(curated, Dict("version" => "2")))
    push!(
        index["defaults"],
        Dict("source" => "datamonger", "name" => "mixed_csv", "version" => "2"),
    )
    registry = reseal_index(index, cache_dir)
    selections = [
        ("mixed_csv", (;), "datamonger:mixed_csv@2"),
        ("mixed_csv", (; version="1"), "datamonger:mixed_csv@1"),
        ("mixed_csv@1", (;), "datamonger:mixed_csv@1"),
        ("mixed_csv", (; source="conformance"), "conformance:mixed_csv@1"),
        ("conformance:mixed_csv", (;), "conformance:mixed_csv@1"),
        ("conformance:mixed_csv", (; version="1"), "conformance:mixed_csv@1"),
        ("conformance:mixed_csv@1", (;), "conformance:mixed_csv@1"),
    ]
    for (name, keywords, expected_id) in selections
        options = (;
            keywords..., registry, cache_dir, offline=true,
        )
        info = data_info(name; options...)
        result = fetch_data(name; options..., return_info=true)
        artifact = fetch_artifact(name; options...)
        @test info.dataset_id == result.info.dataset_id == expected_id
        @test "$(info.source):$(info.name)@$(info.version)" == expected_id
        @test result.info.verification == :decoded
        @test size(result.data) == (5, 4)
        @test bytes2hex(sha256(read(artifact))) == info.artifacts[1]["sha256"]
    end
    for name in (
        "mixed_tsv", "mixed_tsv@1", "mixed_csv@3",
        "conformance:missing", "conformance:mixed_csv@2",
    )
        @test_throws UnknownDatasetError data_info(
            name; registry, cache_dir, offline=true,
        )
    end
end

@testset "invalid dataset references" begin
    registry = Registry("uncached", "0"^64, "https://example.invalid/index")
    ambiguous = [
        (name="mixed_csv@1", source=nothing, version="1"),
        (name="conformance:mixed_csv", source="conformance", version=nothing),
        (name="conformance:mixed_csv", source="other", version=nothing),
        (name="conformance:mixed_csv@1", source=nothing, version="1"),
        (name="conformance:mixed_csv@1", source=nothing, version="2"),
    ]
    malformed = [
        ":mixed_csv", "conformance:", "conformance:mixed_csv@",
        "conformance:mixed_csv@1@2", "conformance:other:mixed_csv",
        " conformance:mixed_csv", "conformance:mixed_csv\n",
        "Conformance:mixed_csv", "conformance:mixed/csv", "mixed_csv@", "mixed_csv@1@2",
    ]
    for operation in (fetch_data, data_info, fetch_artifact)
        for selection in ambiguous
            cache_dir = joinpath(mktempdir(), "cache")
            @test_throws ArgumentError operation(
                selection.name; selection.source, selection.version,
                registry, cache_dir, offline=true,
            )
            @test !isdir(cache_dir)
        end
        for name in malformed
            @test_throws UnknownDatasetError operation(
                name; registry, cache_dir=mktempdir(), offline=true,
            )
        end
    end
end

@testset "public API conformance" begin
    cache_dir = mktempdir()
    seeded = seed_conformance_cache(cache_dir)

    info = data_info(
        "mixed_csv";
        source="conformance",
        registry=seeded.selector,
        cache_dir,
        offline=true,
    )
    @test info.dataset_id == "conformance:mixed_csv@1"
    @test !isempty(info.provenance["provider"])
    @test length(list_data(; registry=seeded.selector, cache_dir, offline=true)) == 5

    table = fetch_data(
        "mixed_csv";
        source="conformance",
        registry=seeded.selector,
        cache_dir,
        offline=true,
    )
    @test table isa DataFrame
    @test size(table) == (5, 4)
    @test table[2, :label] == "quoted, value"
    @test table[3, :label] == "says \"hello\""
    @test ismissing(table[3, :measurement])
    @test eltype(table.measurement) == Union{Missing,Float64}
    @test eltype(table.count) == Union{Missing,Int64}

    cases = read_json("conformance", "cases.json")["cases"]
    expected = Dict(case["dataset"] => case["expected_sha256"] for case in cases)
    for dataset in seeded.index["datasets"]
        result = fetch_data(
            dataset["name"];
            source=dataset["source"],
            version=dataset["version"],
            registry=seeded.selector,
            cache_dir,
            offline=true,
            return_info=true,
        )
        dataset_id = "$(dataset["source"]):$(dataset["name"])@$(dataset["version"])"
        @test result.info.verification == :decoded
        @test result.info.canonical_digest == expected[dataset_id]
    end

    result = fetch_data(
        "mixed_csv";
        source="conformance",
        registry=seeded.selector,
        cache_dir,
        offline=true,
        verify_decoded=false,
        return_info=true,
    )
    @test result.info.verification == :artifact
    @test isnothing(result.info.canonical_form)
    @test_throws UnknownDatasetError data_info(
        "missing";
        source="conformance",
        registry=seeded.selector,
        cache_dir,
        offline=true,
    )

    @test_throws ArtifactSelectionError fetch_artifact(
        "small_libsvm_split";
        source="conformance",
        registry=seeded.selector,
        cache_dir,
        offline=true,
    )
end

@testset "public semantic failures and errata" begin
    cache_dir = mktempdir()
    seeded = seed_conformance_cache(cache_dir)

    index = deepcopy(seeded.index)
    index["schema_version"] = 99
    unsupported_registry = reseal_index(index, cache_dir)
    @test_throws UnsupportedRegistryError list_data(
        ; registry=unsupported_registry, cache_dir, offline=true,
    )

    index = deepcopy(seeded.index)
    index["datasets"][1]["representation"]["decoder_version"] = 3
    unsupported_decoder = reseal_index(index, cache_dir)
    @test_throws UnsupportedDecoderError fetch_data(
        "mixed_csv";
        source="conformance",
        registry=unsupported_decoder,
        cache_dir,
        offline=true,
    )

    index = deepcopy(seeded.index)
    artifact = index["datasets"][1]["artifacts"][1]
    artifact["distribution"] = "metadata-only"
    delete!(artifact, "downloads")
    metadata_only = reseal_index(index, cache_dir)
    @test_throws ArtifactUnavailableError fetch_artifact(
        "mixed_csv";
        source="conformance",
        registry=metadata_only,
        cache_dir,
        offline=true,
    )

    index = deepcopy(seeded.index)
    index["datasets"][1]["representation"]["expect"]["verification"][1]["digest"] =
        repeat("0", 64)
    mismatch = reseal_index(index, cache_dir)
    @test_throws DecodedIntegrityError fetch_data(
        "mixed_csv";
        source="conformance",
        registry=mismatch,
        cache_dir,
        offline=true,
    )

    index = deepcopy(seeded.index)
    dataset = index["datasets"][1]
    replacement = deepcopy(dataset["representation"]["expect"]["verification"][1])
    original = Dict(
        "canonical_form" => 1,
        "algorithm" => "sha256",
        "digest" => repeat("0", 64),
    )
    dataset["representation"]["expect"]["verification"] = Any[original, replacement]
    index["errata"] = Any[Dict(
        "schema_version" => 1,
        "id" => "mixed-csv-verification",
        "release" => index["release"],
        "dataset" => Dict(
            "name" => dataset["name"],
            "version" => dataset["version"],
            "source" => dataset["source"],
        ),
        "target" => Dict(
            "kind" => "verification",
            "canonical_form" => 1,
            "algorithm" => "sha256",
        ),
        "original" => Dict(
            "algorithm" => original["algorithm"],
            "digest" => original["digest"],
            "canonical_form" => original["canonical_form"],
        ),
        "replacement" => replacement,
        "reason" => "The earlier digest was incorrect.",
        "approval" => Dict(
            "maintainer" => "fixture",
            "approved_at" => "2026-09-07",
        ),
    )]
    corrected = reseal_index(index, cache_dir)
    result = fetch_data(
        dataset["name"];
        source=dataset["source"],
        version=dataset["version"],
        registry=corrected,
        cache_dir,
        offline=true,
        return_info=true,
    )
    @test result.info.canonical_digest == replacement["digest"]
end

@testset "semantic taxonomy is complete" begin
    expected = Set(case["expected"] for case in read_json("conformance", "errors.json")["cases"])
    @test Set(keys(Datamonger.SEMANTIC_ERROR_CATEGORIES)) == expected
end

@testset "curated citations" begin
    cache_dir = mktempdir()
    seeded = seed_conformance_cache(cache_dir)
    index = seeded.index
    index["schema_version"] = index["datasets"][1]["schema_version"] = 2
    records = [
        Dict{String,Any}("citation" => "Dataset deposit.", "role" => "dataset", "recommended" => true),
        Dict{String,Any}("citation" => "Collection paper.", "role" => "paper", "recommended" => true,
            "note" => "Describes the observations."),
        Dict{String,Any}("citation" => "Benchmark collection.", "role" => "collection", "recommended" => false),
        Dict{String,Any}("citation" => "Other reference."),
    ]
    provenance = index["datasets"][1]["provenance"]
    provenance["citations"] = records
    provenance["citation_instructions"] = "Please cite both references."
    registry = reseal_index(index, cache_dir)
    options = (; registry, cache_dir, offline=true)
    info = data_info("conformance:mixed_csv@1"; options...)
    result = fetch_data("conformance:mixed_csv@1"; options..., return_info=true)
    @test info.citations == result.info.citations == records
    @test info.citation_instructions == result.info.citation_instructions == "Please cite both references."
    @test result.info.registry_index_sha256 == registry.index_sha256
    @test cite_data("conformance:mixed_csv"; options..., format="records") == records[1:2]
    @test cite_data("conformance:mixed_csv"; options..., format="records", include_all=true) == records
    text = cite_data("conformance:mixed_csv"; options...)
    @test occursin("[dataset] Dataset deposit.", text)
    @test occursin("Describes the observations.", text)
    @test !occursin("Benchmark", text)
    rm(joinpath(cache_dir, "objects"); recursive=true)
    @test cite_data("conformance:mixed_csv"; options...) == text

    delete!(provenance, "citations")
    delete!(provenance, "citation_instructions")
    index["datasets"][1]["schema_version"] = 1
    provenance["citation"] = "Legacy reference."
    registry = reseal_index(index, cache_dir)
    options = (; registry, cache_dir, offline=true)
    @test cite_data("conformance:mixed_csv"; options..., format="records") ==
        [Dict("citation" => "Legacy reference.")]
    @test occursin("No upstream citation recommendation", cite_data("conformance:mixed_csv"; options...))
    delete!(provenance, "citation")
    registry = reseal_index(index, cache_dir)
    @test cite_data("conformance:mixed_csv"; registry, cache_dir, offline=true) ==
        "No citation metadata is recorded."
    @test isempty(cite_data("conformance:mixed_csv"; registry, cache_dir, offline=true, format="records"))

    index["datasets"][1]["schema_version"] = 2
    for record in [
        Dict("citation" => ""), Dict("citation" => "Text", "role" => "other"),
        Dict("citation" => "Text", "recommended" => 1),
        Dict("citation" => "Text", "note" => nothing),
        Dict("citation" => "Text", "extra" => true),
    ]
        provenance["citations"] = [record]
        registry = reseal_index(index, cache_dir)
        @test_throws UnsupportedRegistryError cite_data(
            "conformance:mixed_csv"; registry, cache_dir, offline=true,
        )
    end
    @test_throws ArgumentError cite_data("conformance:mixed_csv"; format="bibtex")
    @test_throws ArgumentError cite_data("conformance:mixed_csv"; include_all=1)
end

@testset "read-only artifact store" begin
    mktempdir() do directory
        private_cache = joinpath(directory, "seed")
        seeded = seed_conformance_cache(private_cache)
        store = joinpath(directory, "store")
        mkpath(joinpath(store, "store-v1"))
        index_dir = joinpath(store, "store-v1", "indexes")
        artifacts = joinpath(store, "store-v1", "artifacts")
        mv(joinpath(private_cache, "registries"), index_dir)
        mv(joinpath(private_cache, "objects"), artifacts)
        cache = joinpath(directory, "unused-cache")
        registry = seeded.selector
        withenv("DATAMONGER_STORE" => store) do
            name = "conformance:mixed_csv@1"
            @test data_info(name; registry, cache_dir=cache, offline=true).dataset_id == name
            @test any(info -> info.dataset_id == name, list_data(; registry, cache_dir=cache))
            @test cite_data(name; registry, cache_dir=cache) isa AbstractString
            result = fetch_data(name; registry, cache_dir=cache, offline=true, return_info=true)
            @test result.info.verification == :decoded
            @test size(result.data) == (5, 4)
            path = fetch_artifact(name; registry, cache_dir=cache)
            @test startswith(path, artifacts)
            @test !ispath(cache)
            @test readdir(store) == ["store-v1"]
            try
                Sys.isunix() && chmod(store, 0o100)
                @test fetch_artifact(name; registry, cache_dir=missing, offline=true) == path
            finally
                Sys.isunix() && chmod(store, 0o700)
            end

            withenv("DATAMONGER_STORE" => joinpath(directory, "missing")) do
                @test fetch_artifact(name; registry, store_dir=store, cache_dir=cache) == path
                @test_throws CacheError fetch_artifact(name; registry, cache_dir=cache)
            end
            cached = joinpath(cache, "objects", "sha256", basename(path))
            mkpath(dirname(cached))
            cp(path, cached)
            write(path, "corrupt")
            @test fetch_artifact(name; registry, cache_dir=cache, offline=true) == cached
            rm(cached)
            @test_throws OfflineError fetch_artifact(name; registry, cache_dir=cache, offline=true)
            write(joinpath(index_dir, "sha256", registry.index_sha256), "corrupt")
            @test_throws RegistryOfflineError data_info(name; registry, cache_dir=cache, offline=true)
        end
    end
end
