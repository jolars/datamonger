#include "datamonger.h"
#include <assert.h>
#include <string.h>

static DmBytes bytes(const char *text) {
    DmBytes value = {(const uint8_t *)text, strlen(text)};
    return value;
}

int main(int argc, char **argv) {
    assert(argc == 2);
    assert(dm_abi_version() == 1);
    DmArtifact artifact = {bytes(argv[1]), 0};
    DmLibsvmOptions options = {4, 2, bytes("response")};
    DmResult *decoded = dm_decode_libsvm(artifact, options, bytes(""));
    assert(dm_result_status(decoded) == 0);
    assert(dm_result_count(decoded) == 2);
    DmComponent components[2];
    components[0] = *dm_result_component(decoded, 0);
    components[1] = *dm_result_component(decoded, 1);
    assert(components[0].kind == 2 && components[0].data_type == 1);
    assert(components[0].row_offsets.len == components[0].rows + 1);
    assert(components[1].kind == 1 && components[1].data_type == 2);
    assert(dm_result_component(decoded, 2) == NULL);
    DmResult *canonical = dm_canonical(components, 2, 1);
    assert(dm_result_status(canonical) == 0);
    assert(dm_result_digest(canonical).len == 32);
    assert(dm_result_bytes(canonical).len > 10);
    assert(memcmp(dm_result_bytes(canonical).data, "DMCF", 4) == 0);
    dm_result_free(decoded);
    assert(memcmp(dm_result_bytes(canonical).data, "DMCF", 4) == 0);
    dm_result_free(canonical);
    DmResult *invalid = dm_canonical(NULL, 1, 0);
    assert(dm_result_status(invalid) == 3);
    assert(dm_result_error(invalid).len > 0);
    dm_result_free(invalid);
    const uint64_t shape[] = {1, 1, 2};
    const uint8_t values[] = {11, 42};
    const uint8_t valid[] = {1, 0};
    DmComponentV2 array = {
        {bytes("image"), 4, 5, 0, 0, values, 2, {valid, 2}, {NULL, 0}, {NULL, 0}},
        {shape, 3}
    };
    DmResult *canonical_v2 = dm_canonical_v2(&array, 1, 1);
    assert(dm_result_status(canonical_v2) == 0);
    DmBytes encoded = dm_result_bytes(canonical_v2);
    assert(encoded.len == 49);
    assert(memcmp(encoded.data, "DMCF\x02\x00", 6) == 0);
    assert(encoded.data[19] == 4 && encoded.data[20] == 5 && encoded.data[21] == 3);
    assert(encoded.data[46] == 1 && encoded.data[47] == 11 && encoded.data[48] == 0);
    dm_result_free(canonical_v2);
    dm_result_free(NULL);
    return 0;
}
