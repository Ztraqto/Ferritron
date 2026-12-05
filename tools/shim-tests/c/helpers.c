/* Exported wrappers around the static inline helpers of ferritron_events.h, for the Rust tests.
   Compiled as C and as C++ (PREFIX gives each build its own names). */
#include "ferritron_events.h"

#ifdef __cplusplus
#define PREFIX(name) cpp_##name
#else
#define PREFIX(name) c_##name
#endif

#ifdef __cplusplus
extern "C" {
#endif

bool PREFIX(from_midi)(uint32_t offset, uint8_t b0, uint8_t b1, uint8_t b2, ferritron_event* out) {
    return ferritron_event_from_midi(offset, b0, b1, b2, out);
}

bool PREFIX(to_midi)(const ferritron_event* e, uint8_t* out, uint32_t* len) {
    return ferritron_event_to_midi(e, out, len);
}

void PREFIX(sort_events)(ferritron_event* events, ferritron_event* scratch, uint32_t n) {
    ferritron_sort_events(events, scratch, n);
}

bool PREFIX(is_quiet)(const float* p, uint32_t n) {
    return ferritron_is_quiet(p, n);
}

uint32_t PREFIX(sizeof_event)(void) {
    return (uint32_t)sizeof(ferritron_event);
}

#ifdef __cplusplus
}
#endif
