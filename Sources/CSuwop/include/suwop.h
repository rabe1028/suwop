#ifndef SUWOP_H
#define SUWOP_H
#include <stdint.h>
#include <stddef.h>
uint64_t suwop_open(const char *root);
uint8_t *suwop_query(uint64_t handle, uint32_t query, const uint8_t *input, size_t len, size_t *out_len);
void suwop_query_free(uint8_t *ptr, size_t len);
uint64_t suwop_new(void);
void suwop_drop(uint64_t handle);
char *suwop_call(uint64_t handle, uint32_t action, const char *input);
void suwop_free(char *value);
uint64_t suwop_hash_new(void);
void suwop_hash_cancel(uint64_t handle);
void suwop_hash_drop(uint64_t handle);
uint64_t suwop_presentation_new(void);
void suwop_presentation_drop(uint64_t handle);
#endif
