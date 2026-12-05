/* Exported wrappers around ferritron_megalink.h, for the Rust tests. Compiled as C and as C++
   (ML_PREFIX gives each build its own names). */
#include <stdlib.h>
#include "ferritron_megalink.h"

#ifdef __cplusplus
#define ML_PREFIX(name) cpp_ml_##name
extern "C" {
#else
#define ML_PREFIX(name) c_ml_##name
#endif

/* NULL and *err set when the channel cannot be joined. */
ferritron_megalink_reader* ML_PREFIX(join)(const char* name_space, const char* channel, int* err) {
    ferritron_megalink_reader* r = (ferritron_megalink_reader*)malloc(sizeof(ferritron_megalink_reader));
    *err = ferritron_megalink_join(r, name_space, channel);
    if (*err != FERRITRON_MEGALINK_OK) {
        free(r);
        return NULL;
    }
    return r;
}

void ML_PREFIX(close)(ferritron_megalink_reader* r) {
    ferritron_megalink_close(r);
    free(r);
}

int ML_PREFIX(read)(ferritron_megalink_reader* r, void* out, size_t len, ferritron_megalink_record* rec) {
    return ferritron_megalink_read(r, out, len, rec);
}

int ML_PREFIX(wait)(ferritron_megalink_reader* r, uint32_t ms) { return ferritron_megalink_wait(r, ms); }
size_t ML_PREFIX(max_record)(const ferritron_megalink_reader* r) { return ferritron_megalink_max_record(r); }
size_t ML_PREFIX(pending)(const ferritron_megalink_reader* r) { return ferritron_megalink_pending(r); }
int ML_PREFIX(has_writer)(const ferritron_megalink_reader* r, uint64_t within_ns) { return ferritron_megalink_has_writer(r, within_ns); }
uint64_t ML_PREFIX(lost_records)(const ferritron_megalink_reader* r) { return r->lost_records; }
uint64_t ML_PREFIX(lost_bytes)(const ferritron_megalink_reader* r) { return r->lost_bytes; }
uint64_t ML_PREFIX(capacity)(const ferritron_megalink_reader* r) { return r->capacity; }
uint64_t ML_PREFIX(now_ns)(void) { return ferritron_megalink_now_ns(); }
uint32_t ML_PREFIX(sizeof_control)(void) { return (uint32_t)sizeof(ferritron_megalink_control); }

#ifdef __cplusplus
}
#endif
