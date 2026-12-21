#ifndef SUWOP_H
#define SUWOP_H
#include <stdint.h>
#include <stddef.h>
uint64_t suwop_open(const char *root);
uint8_t *suwop_query(uint64_t handle, uint32_t query, const uint8_t *input, size_t len, size_t *out_len);
void suwop_query_free(uint8_t *ptr, size_t len);
void suwop_drop(uint64_t handle);
char *suwop_call(uint64_t handle, uint32_t action, const char *input);
void suwop_free(char *value);
uint64_t suwop_hash_new(void);
void suwop_hash_cancel(uint64_t handle);
void suwop_hash_drop(uint64_t handle);
uint64_t suwop_fingerprint_new(void);
uint8_t suwop_fingerprint_feed(uint64_t handle, const uint8_t *bytes, size_t len);
char *suwop_fingerprint_finish(uint64_t handle);
void suwop_fingerprint_drop(uint64_t handle);
#endif
