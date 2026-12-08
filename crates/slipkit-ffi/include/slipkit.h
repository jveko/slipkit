/*
 * slipkit: one API for receipt printers.
 *
 * This header declares the C ABI of the slipkit native library. A caller
 * passes UTF-8 bytes with their length and owns nothing it passes. The length
 * must match the buffer. Each call
 * returns an owned result that the caller frees once with
 * slipkit_result_free, after copying out what it needs.
 *
 * A result carries either outputs or an error, never both. A call in ABI 1
 * returns a result, never null. An empty output is reported as absent: a null
 * pointer and a length of 0. The accessors return a null pointer when their
 * kind of output is absent, and a null len makes an accessor return null
 * without writing; a null result writes 0. Errors are JSON:
 * {"kind": "...", "message": "...", "path": "...", "printed": "..."} where
 * path and printed are optional. kind is one of invalid_input, invalid_json,
 * schema, invalid_value, render, unsupported, unknown_profile,
 * ambiguous_profile, transport or internal; message is human-readable.
 * printed appears only on errors from slipkit_print_tcp and is "nothing" or
 * "maybe".
 *
 * Every function may block. Calls are independent: no function keeps a lock
 * while it waits on a printer, so calls on different threads run in parallel.
 * There is no callback into the caller.
 */
#ifndef SLIPKIT_H
#define SLIPKIT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The version of the surface this header describes. */
#define SLIPKIT_ABI_VERSION 1

/* An owned result of one call. */
typedef struct SlipkitResult SlipkitResult;

/* Returns the version of the surface the library implements. */
uint32_t slipkit_abi_version(void);

/* Returns every bundled printer profile as a JSON array. */
SlipkitResult *slipkit_profiles(void);

/* Draws a document as a PNG preview. */
SlipkitResult *slipkit_preview(const uint8_t *document_json, size_t document_len,
                               const uint8_t *profile, size_t profile_len,
                               const uint8_t *options_json, size_t options_len);

/* Encodes a document as printer bytes and returns the report as JSON. */
SlipkitResult *slipkit_encode(const uint8_t *document_json, size_t document_len,
                              const uint8_t *profile, size_t profile_len,
                              const uint8_t *options_json, size_t options_len);

/* Prints a document over TCP and returns the report as JSON. */
SlipkitResult *slipkit_print_tcp(const uint8_t *address, size_t address_len,
                                 const uint8_t *document_json, size_t document_len,
                                 const uint8_t *profile, size_t profile_len,
                                 const uint8_t *options_json, size_t options_len);

/* Writes the length into *len and returns the output bytes, or null. */
const uint8_t *slipkit_result_bytes(const SlipkitResult *result, size_t *len);

/* Writes the length into *len and returns the output JSON, or null. */
const uint8_t *slipkit_result_json(const SlipkitResult *result, size_t *len);

/* Writes the length into *len and returns the error JSON, or null. */
const uint8_t *slipkit_result_error(const SlipkitResult *result, size_t *len);

/* Frees a result and its buffers. A null result is allowed and does nothing. */
void slipkit_result_free(SlipkitResult *result);

#ifdef __cplusplus
}
#endif

#endif
