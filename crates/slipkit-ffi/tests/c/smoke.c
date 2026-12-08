#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "slipkit.h"

static int fail(const char *what) {
    fprintf(stderr, "slipkit smoke: %s\n", what);
    return 1;
}

static int has_prefix(const uint8_t *bytes, size_t len, const char *prefix) {
    size_t n = strlen(prefix);
    return len >= n && memcmp(bytes, prefix, n) == 0;
}

static int contains(const uint8_t *haystack, size_t len, const char *needle) {
    size_t n = strlen(needle);
    for (size_t i = 0; i + n <= len; i++) {
        if (memcmp(haystack + i, needle, n) == 0) {
            return 1;
        }
    }
    return 0;
}

int main(void) {
    if (slipkit_abi_version() != SLIPKIT_ABI_VERSION) {
        return fail("the library and header disagree on the ABI version");
    }
    slipkit_result_free(NULL);

    const char *document = "{\"schema\":1,\"root\":{\"type\":\"text\",\"content\":\"Hello\"}}";
    const char *profile = "TM-T88V";
    SlipkitResult *encoded = slipkit_encode(
        (const uint8_t *)document, strlen(document),
        (const uint8_t *)profile, strlen(profile), NULL, 0);
    if (encoded == NULL) {
        return fail("encode returned a null result");
    }
    size_t len = 0;
    const uint8_t *bytes = slipkit_result_bytes(encoded, &len);
    if (bytes == NULL || len == 0) {
        slipkit_result_free(encoded);
        return fail("encode returned no bytes");
    }
    if (!has_prefix(bytes, len, "\x1B\x40")) {
        slipkit_result_free(encoded);
        return fail("the encoded bytes do not start with the initialize command");
    }
    const uint8_t *json = slipkit_result_json(encoded, &len);
    if (json == NULL || len == 0) {
        slipkit_result_free(encoded);
        return fail("encode returned no report");
    }
    if (slipkit_result_error(encoded, &len) != NULL || len != 0) {
        slipkit_result_free(encoded);
        return fail("a successful result carries an error");
    }
    slipkit_result_free(encoded);

    SlipkitResult *profile_list = slipkit_profiles();
    if (profile_list == NULL) {
        return fail("profiles returned a null result");
    }
    json = slipkit_result_json(profile_list, &len);
    if (json == NULL || len < 2 || json[0] != '[') {
        slipkit_result_free(profile_list);
        return fail("profiles did not return a JSON array");
    }
    slipkit_result_free(profile_list);

    const char *wrong = "{\"schema\":2,\"root\":{\"type\":\"text\",\"content\":\"Hello\"}}";
    SlipkitResult *failed = slipkit_preview(
        (const uint8_t *)wrong, strlen(wrong),
        (const uint8_t *)profile, strlen(profile), NULL, 0);
    if (failed == NULL) {
        return fail("preview returned a null result");
    }
    const uint8_t *error = slipkit_result_error(failed, &len);
    if (error == NULL || len == 0) {
        slipkit_result_free(failed);
        return fail("a failed result carries no error");
    }
    if (slipkit_result_bytes(failed, &len) != NULL || len != 0) {
        slipkit_result_free(failed);
        return fail("a failed result carries output bytes");
    }
    slipkit_result_free(failed);

    const char *bad_address = "127.0.0.1:abc";
    SlipkitResult *print_failed = slipkit_print_tcp(
        (const uint8_t *)bad_address, strlen(bad_address),
        (const uint8_t *)document, strlen(document),
        (const uint8_t *)profile, strlen(profile), NULL, 0);
    if (print_failed == NULL) {
        return fail("print_tcp returned a null result");
    }
    const uint8_t *print_error = slipkit_result_error(print_failed, &len);
    if (print_error == NULL || !contains(print_error, len, "\"kind\":\"transport\"")) {
        slipkit_result_free(print_failed);
        return fail("print_tcp did not report the address as a transport error");
    }
    slipkit_result_free(print_failed);

    return 0;
}
