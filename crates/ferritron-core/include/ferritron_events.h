/* Helpers shims share for what they hand to process() (ABI 3).
 *
 * Notes and MIDI: shims collect them from the host in whatever order the
 * format delivers them and then call ferritron_sort_events() once:
 * O(n log n), stable (events at the same offset keep their order), and it
 * allocates nothing on the heap. A block that is already in order (one
 * parameter's points, or notes alone) costs a single pass. */
#ifndef FERRITRON_EVENTS_H
#define FERRITRON_EVENTS_H

#include "ferritron_abi.h"
#include <string.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Whether `events[0..n)` is sorted by offset. */
static inline bool ferritron_events_sorted(const ferritron_event* events, uint32_t n) {
    for (uint32_t i = 1; i < n; ++i)
        if (events[i - 1].offset > events[i].offset)
            return false;
    return true;
}

/* Sorts `events[0..n)` by offset. `scratch` holds n events (the caller's
 * stack or a preallocated buffer); it is only touched when the input is not
 * already in order. Bottom-up merge sort: stable. */
static inline void ferritron_sort_events(ferritron_event* events, ferritron_event* scratch, uint32_t n) {
    if (ferritron_events_sorted(events, n))
        return;
    ferritron_event* from = events;
    ferritron_event* to = scratch;
    for (uint32_t width = 1; width < n; width *= 2) {
        for (uint32_t lo = 0; lo < n; lo += 2 * width) {
            uint32_t mid = lo + width < n ? lo + width : n;
            uint32_t hi = lo + 2 * width < n ? lo + 2 * width : n;
            uint32_t a = lo, b = mid, k = lo;
            while (a < mid && b < hi)
                to[k++] = from[b].offset < from[a].offset ? from[b++] : from[a++];
            while (a < mid)
                to[k++] = from[a++];
            while (b < hi)
                to[k++] = from[b++];
        }
        ferritron_event* t = from;
        from = to;
        to = t;
    }
    if (from != events)
        for (uint32_t i = 0; i < n; ++i)
            events[i] = from[i];
}

/* Parameter changes go to process() as one queue per parameter. A format that delivers them as
   one list (CLAP, VST2, AAX) groups them with ferritron_group_queues(): `ids[i]` and `points[i]`
   are the changes in time order (n of them); the queues get their points in `out_points` (room
   for n) and are written to `queues` (room for FERRITRON_MAX_PARAM_QUEUES). Returns how many.
   A change of a parameter past that many goes to overflow(ctx, id, normalized) in time order
   (the shim sets it with set_param before process: its time in the block is lost). No heap. */
static inline uint32_t ferritron_group_queues(const uint32_t* ids, const ferritron_param_point* points, uint32_t n,
                                              ferritron_param_point* out_points, ferritron_param_queue* queues,
                                              void (*overflow)(void* ctx, uint32_t id, double normalized), void* ctx) {
    uint32_t nq = 0, last = 0, i, k, at = 0;
    for (i = 0; i < n; i++) {
        if (!(last < nq && queues[last].id == ids[i])) {
            for (last = 0; last < nq && queues[last].id != ids[i]; last++) {}
            if (last == nq) {
                if (nq == FERRITRON_MAX_PARAM_QUEUES) continue;
                queues[nq].id = ids[i];
                queues[nq].count = 0;
                nq++;
            }
        }
        queues[last].count++;
    }
    for (k = 0; k < nq; k++) {
        queues[k].points = out_points + at;
        at += queues[k].count;
        queues[k].count = 0;
    }
    last = 0;
    for (i = 0; i < n; i++) {
        if (!(last < nq && queues[last].id == ids[i])) {
            for (last = 0; last < nq && queues[last].id != ids[i]; last++) {}
        }
        if (last == nq) {
            if (overflow) overflow(ctx, ids[i], points[i].normalized);
            last = 0;
            continue;
        }
        ((ferritron_param_point*)queues[last].points)[queues[last].count++] = points[i];
    }
    return nq;
}

/* Silence, as process() judges it: no sample's magnitude above FERRITRON_QUIET_LEVEL (1e-6,
   -120 dBFS; NaN counts as quiet, it is not sound). The same as ferritron_core's own check. The
   samples are tested as bits, not as floats: shims run before the plugin turns denormals off,
   and a float compare of a denormal is slow on x86. */
#define FERRITRON_QUIET_LEVEL 1e-6f
#define FERRITRON_QUIET_BITS 0x358637BDu /* the bits of 1e-6f */

static inline bool ferritron_sample_quiet(uint32_t bits) {
    const uint32_t mag = bits & 0x7FFFFFFFu;
    return mag <= FERRITRON_QUIET_BITS || mag > 0x7F800000u; /* small, or NaN */
}

/* Whether `n` samples are silence (returns at the first loud one). */
static inline bool ferritron_is_quiet(const float* p, uint32_t n) {
    uint32_t i, bits;
    for (i = 0; i < n; i++) {
        memcpy(&bits, &p[i], sizeof bits);
        if (!ferritron_sample_quiet(bits)) return false;
    }
    return true;
}

/* Copies `n` samples and tells whether they are silence. `dst` and `src` must not overlap.
   memcpy does the copy (the C library's is vectorized; a loop that also tests each sample was
   not, and cost 0.65 ns per sample with MSVC). The test then reads the copy, already in the
   cache, and stops at the first loud sample: in a busy block that is one of the first, so the
   input is still read about once (RT-5). Only a silent block is read twice. */
static inline bool ferritron_copy_quiet(float* dst, const float* src, uint32_t n) {
    memcpy(dst, src, (size_t)n * sizeof(float));
    return ferritron_is_quiet(dst, n);
}

/* (2.1) One MIDI channel message as an event, the same in every shim and in the Rust adapters
   (ferritron_core::abi::Event::from_midi): note on (velocity 0: note off), note off, and the other
   channel messages 0xA0..0xE0 (poly pressure, controller, program, channel pressure, pitch bend)
   as FERRITRON_EVENT_MIDI. Data bytes are taken as 7 bits. False for system messages (0xF0..) and
   bytes without a status bit: the caller skips them. */
static inline bool ferritron_event_from_midi(uint32_t offset, uint8_t b0, uint8_t b1, uint8_t b2, ferritron_event* out) {
    const uint8_t status = b0 & 0xF0, channel = b0 & 0x0F, d1 = b1 & 0x7F, d2 = b2 & 0x7F;
    memset(out, 0, sizeof *out);
    out->offset = offset;
    if (status == 0x90 || status == 0x80) {
        out->type = status == 0x90 && d2 > 0 ? FERRITRON_EVENT_NOTE_ON : FERRITRON_EVENT_NOTE_OFF;
        out->data.note.note_id = -1;
        out->data.note.channel = channel;
        out->data.note.key = d1;
        out->data.note.velocity = (float)d2 / 127.0f;
        return true;
    }
    if (status >= 0xA0 && status <= 0xE0) {
        out->type = FERRITRON_EVENT_MIDI;
        out->data.midi.status = status;
        out->data.midi.channel = channel;
        out->data.midi.data1 = d1;
        out->data.midi.data2 = d2;
        return true;
    }
    return false;
}

/* (2.1) An event as a MIDI channel message: notes and FERRITRON_EVENT_MIDI; false for others.
   Velocity is rounded to 0..127 (a note on keeps at least 1, as 0 would mean note off). Returns
   the message length in `*len`: 2 for program change and channel pressure, else 3. */
static inline bool ferritron_event_to_midi(const ferritron_event* e, uint8_t out[3], uint32_t* len) {
    if (e->type == FERRITRON_EVENT_NOTE_ON || e->type == FERRITRON_EVENT_NOTE_OFF) {
        const float v = e->data.note.velocity;
        int vel = v != v ? 0 : v <= 0.0f ? 0 : v >= 1.0f ? 127 : (int)(v * 127.0f + 0.5f);
        if (e->type == FERRITRON_EVENT_NOTE_ON && vel == 0) vel = 1;
        out[0] = (uint8_t)((e->type == FERRITRON_EVENT_NOTE_ON ? 0x90 : 0x80) | (e->data.note.channel & 0x0F));
        out[1] = (uint8_t)(e->data.note.key & 0x7F);
        out[2] = (uint8_t)vel;
        *len = 3;
        return true;
    }
    if (e->type == FERRITRON_EVENT_MIDI) {
        const uint8_t status = e->data.midi.status & 0xF0;
        if (status < 0x80 || status > 0xE0) return false;
        out[0] = (uint8_t)(status | (e->data.midi.channel & 0x0F));
        out[1] = e->data.midi.data1 & 0x7F;
        out[2] = e->data.midi.data2 & 0x7F;
        *len = status == 0xC0 || status == 0xD0 ? 2 : 3;
        return true;
    }
    return false;
}

#ifdef __cplusplus
}
#endif

#endif /* FERRITRON_EVENTS_H */
