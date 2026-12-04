@testset "graph and HIF retrieval" begin
    cases = read_json("conformance", "graphs.json")["cases"]
    for case in cases
        mktempdir() do cache_dir
            registry = seed_split_case(case, cache_dir)
            reference = "conformance:$(case["id"])@1"
            Datamonger._native_symbol(:dm_abi_version)
            edge_list = case["id"] == "hyperedge-list"
            symbol = case["id"] == "graph" ? :dm_assemble_graph :
                edge_list ? :dm_decode_hyperedge_list_v1 : :dm_decode_hif
            if Datamonger.Libdl.dlsym_e(Datamonger._NATIVE_LIBRARY[], symbol) == C_NULL
                edge_list && @test get(ENV, "DM_REQUIRE_HYPEREDGE_LIST", "") != "true"
                @test_throws UnsupportedDecoderError fetch_data(reference; registry, cache_dir, offline=true)
                return
            end
            result = fetch_data(reference; registry, cache_dir, offline=true, return_info=true)
            @test result.info.canonical_digest == bytes2hex(sha256(hex2bytes(case["expected_hex"])))
            @test Set(keys(result.info.artifact_digests)) == Set(keys(case["artifact_paths"]))
            if case["id"] == "graph"
                @test result.data isa GraphDataset
                @test result.data.nodes.id == [9007199254740993, 7]
                @test result.data.edges.source == fill(9007199254740993, 2)
            elseif edge_list
                @test result.data isa HypergraphDataset
                @test !result.data.directed
                @test result.data.nodes.id == ["isolate", "first", "second"]
                @test isequal(result.data.nodes.label, ["retained", "known", missing])
                @test result.data.hyperedges.id == [0, 1]
                @test isequal(result.data.hyperedges.weight, [2.5, missing])
                @test result.data.incidences.edge == [0, 0, 1, 1]
            else
                @test result.data isa HypergraphDataset
                @test result.data.nodes.id == ["isolate", "inferred"]
                @test ismissing(result.data.nodes.label[2])
                @test result.data.hyperedges.id == [9007199254740993]
            end
        end
    end
end
