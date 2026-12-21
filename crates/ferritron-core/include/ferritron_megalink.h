/* ferritron_megalink.h: reads Ferritron MegaLink channels from C and C++ (the reader side only).
 *
 * MegaLink (`ferritron::megalink`) carries streams of records between plugins, apps and
 * processes through named shared memory. This header lets a program that is not written with
 * Ferritron follow a channel: an OBS source, a streaming tool, a game engine. It is the format
 * "MegaLink 1" (`FML1`): the layout below is fixed for that format, and a channel of another
 * format is refused (FERRITRON_MEGALINK_INCOMPATIBLE).
 *
 * One header, no library: every function is `static inline`. Windows (named file mappings in the
 * session's `Local\` namespace) and Unix (`shm_open`); 64-bit targets only.
 *
 *     ferritron_megalink_reader r;
 *     if (ferritron_megalink_join(&r, "com.example.recorder", "take 1") == FERRITRON_MEGALINK_OK) {
 *         unsigned char* buf = malloc(ferritron_megalink_max_record(&r));
 *         ferritron_megalink_record rec;
 *         for (;;) {
 *             int got = ferritron_megalink_read(&r, buf, ferritron_megalink_max_record(&r), &rec);
 *             if (got == 1) { use rec.tag, rec.time_ns, buf[0 .. rec.len) }
 *             else ferritron_megalink_wait(&r, 10);
 *         }
 *         ferritron_megalink_close(&r);
 *     }
 *
 * Like the Rust reader: it starts at the next record written, never returns a torn record, and
 * when the writer got more than the ring's capacity ahead it skips to the newest data and counts
 * what it lost (`lost_records`, `lost_bytes`). Reading never blocks the writer. Time stamps are on
 * ferritron_megalink_now_ns(), the clock every process of the machine shares (Windows:
 * QueryPerformanceCounter, the clock of OBS's os_gettime_ns(); Unix: CLOCK_MONOTONIC).
 *
 * A reader is not thread-safe: use one per thread. Several readers of one channel are fine.
 */
#ifndef FERRITRON_MEGALINK_H
#define FERRITRON_MEGALINK_H

#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <stdio.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#define FERRITRON_MEGALINK_UNDEF_LEAN
#endif
#include <windows.h>
#ifdef FERRITRON_MEGALINK_UNDEF_LEAN
#undef WIN32_LEAN_AND_MEAN
#undef FERRITRON_MEGALINK_UNDEF_LEAN
#endif
#else
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#endif

#if defined(_MSC_VER) && !defined(__clang__)
#include <intrin.h>
#endif

#ifdef __cplusplus
extern "C" {
#endif

#if defined(__cplusplus)
static_assert(sizeof(void*) == 8, "ferritron_megalink.h supports 64-bit targets only");
#else
_Static_assert(sizeof(void*) == 8, "ferritron_megalink.h supports 64-bit targets only");
#endif

/* ---- The format (MegaLink 1) ------------------------------------------------------------- */

#define FERRITRON_MEGALINK_MAGIC 0x314c4d46u /* "FML1", little endian */
#define FERRITRON_MEGALINK_VERSION 1u
#define FERRITRON_MEGALINK_MIN_CAPACITY (4u << 10)
#define FERRITRON_MEGALINK_MAX_CAPACITY (1u << 30)
/* Bytes in front of each record in the ring: len u32, tag u32, time_ns u64, seq u64. */
#define FERRITRON_MEGALINK_RECORD_HEADER 24u
/* Every shared region starts with this many bytes (a count of the processes that map it). */
#define FERRITRON_MEGALINK_REGION_HEADER 64u

/* The channel's shared state (after the region header of the "mega" region). */
typedef struct ferritron_megalink_control {
    volatile uint32_t magic;
    volatile uint32_t version;
    volatile uint64_t capacity;       /* ring bytes, a power of two; 0 until the first user sets it */
    volatile uint64_t writer;         /* the writer's token (process id in the high half); 0 = none */
    volatile uint64_t writer_beat_ns; /* when the writer last wrote or said it is there */
    volatile uint64_t reader_beat_ns; /* when a reader last looked */
    volatile uint64_t reserve;        /* end of the record being written */
    volatile uint64_t head;           /* end of the last complete record */
    volatile uint64_t records;        /* records written so far */
    uint64_t reserved[8];
} ferritron_megalink_control;

/* ---- Results ------------------------------------------------------------------------------ */

enum {
    FERRITRON_MEGALINK_OK = 0,
    /* Nobody made the channel yet (try again later). */
    FERRITRON_MEGALINK_NOT_FOUND = -1,
    /* The channel is of another MegaLink format, or its header is damaged. */
    FERRITRON_MEGALINK_INCOMPATIBLE = -2,
    /* The operating system refused (see errno / GetLastError). */
    FERRITRON_MEGALINK_ERROR = -3,
    /* ferritron_megalink_read: the next record is larger than the buffer (record->len says how
       large); it stays next. */
    FERRITRON_MEGALINK_TOO_SMALL = -4
};

typedef struct ferritron_megalink_record {
    uint32_t tag;     /* the writer's tag (what kind of record) */
    uint32_t len;     /* payload bytes */
    uint64_t time_ns; /* when it was written, on ferritron_megalink_now_ns() */
    uint64_t seq;     /* its number in the stream from 0; a gap means records were lost */
} ferritron_megalink_record;

typedef struct ferritron_megalink_reader {
    unsigned char* control_region; /* mapped, region header included */
    unsigned char* ring_region;
    size_t control_len, ring_len;
    uint64_t capacity;
    uint64_t cursor;
    uint64_t next_seq;
    int has_next_seq;
    uint64_t lost_records; /* records lost because the writer got a full ring ahead */
    uint64_t lost_bytes;   /* ring bytes skipped */
#if defined(_WIN32)
    HANDLE control_handle, ring_handle;
#else
    char control_name[64], ring_name[64];
#endif
} ferritron_megalink_reader;

/* ---- Atomics (the same orderings as the Rust reader) -------------------------------------- */

#if defined(_MSC_VER) && !defined(__clang__)
static inline uint64_t ferritron_megalink__load_acquire(const volatile uint64_t* p) {
#if defined(_M_ARM64)
    return __ldar64((unsigned __int64 volatile*)p);
#else
    uint64_t v = *p; /* aligned 64-bit loads are atomic on x64, and ordered */
    _ReadWriteBarrier();
    return v;
#endif
}
static inline uint64_t ferritron_megalink__load_relaxed(const volatile uint64_t* p) { return *p; }
static inline uint32_t ferritron_megalink__load32_acquire(const volatile uint32_t* p) {
#if defined(_M_ARM64)
    return __ldar32((unsigned __int32 volatile*)p);
#else
    uint32_t v = *p;
    _ReadWriteBarrier();
    return v;
#endif
}
static inline void ferritron_megalink__store_relaxed(volatile uint64_t* p, uint64_t v) { *p = v; }
static inline void ferritron_megalink__fence_acquire(void) {
#if defined(_M_ARM64)
    __dmb(_ARM64_BARRIER_ISHLD);
#else
    _ReadWriteBarrier();
#endif
}
static inline void ferritron_megalink__users_add(unsigned char* region, int delta) {
    _InterlockedExchangeAdd((volatile long*)region, (long)delta);
}
static inline int ferritron_megalink__users_sub_is_last(unsigned char* region) {
    return _InterlockedExchangeAdd((volatile long*)region, -1) == 1;
}
#else
static inline uint64_t ferritron_megalink__load_acquire(const volatile uint64_t* p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static inline uint64_t ferritron_megalink__load_relaxed(const volatile uint64_t* p) { return __atomic_load_n(p, __ATOMIC_RELAXED); }
static inline uint32_t ferritron_megalink__load32_acquire(const volatile uint32_t* p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static inline void ferritron_megalink__store_relaxed(volatile uint64_t* p, uint64_t v) { __atomic_store_n(p, v, __ATOMIC_RELAXED); }
static inline void ferritron_megalink__fence_acquire(void) { __atomic_thread_fence(__ATOMIC_ACQUIRE); }
static inline void ferritron_megalink__users_add(unsigned char* region, int delta) {
    __atomic_fetch_add((volatile uint32_t*)region, (uint32_t)delta, __ATOMIC_ACQ_REL);
}
static inline int ferritron_megalink__users_sub_is_last(unsigned char* region) {
    return __atomic_fetch_sub((volatile uint32_t*)region, 1u, __ATOMIC_ACQ_REL) == 1u;
}
#endif

/* ---- The clock ---------------------------------------------------------------------------- */

/* Nanoseconds on the clock of the records' time stamps (monotonic, the same in every process). */
static inline uint64_t ferritron_megalink_now_ns(void) {
#if defined(_WIN32)
    LARGE_INTEGER count, freq;
    QueryPerformanceCounter(&count);
    QueryPerformanceFrequency(&freq);
    uint64_t c = (uint64_t)count.QuadPart, f = (uint64_t)(freq.QuadPart > 0 ? freq.QuadPart : 1);
    /* floor(c * 1e9 / f) without 128-bit arithmetic (the same value as the Rust clock). */
    return (c / f) * 1000000000ull + (c % f) * 1000000000ull / f;
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ull + (uint64_t)ts.tv_nsec;
#endif
}

/* ---- Names -------------------------------------------------------------------------------- */

/* The region name for `kind` and the key's bytes (FNV-1a 64, as `shmem::name_for`). */
static inline void ferritron_megalink__name(char* out, size_t out_len, const char* kind, const char* const* parts, size_t n_parts) {
    uint64_t hash = 0xcbf29ce484222325ull;
    for (size_t i = 0; i < n_parts; i++) {
        if (i > 0) {
            hash = (hash ^ 0x1fu) * 0x00000100000001b3ull;
        }
        for (const unsigned char* b = (const unsigned char*)parts[i]; *b; b++) {
            hash = (hash ^ *b) * 0x00000100000001b3ull;
        }
    }
    snprintf(out, out_len, "ferritron-%s-%016llx", kind, (unsigned long long)hash);
}

/* The `shm_open` path of `name`. macOS accepts 31 bytes at most (PSHMNAMLEN), so a longer name
 * becomes `/fr-` and the FNV-1a 64 hash of the whole name (as `shmem::short_path`). */
static inline void ferritron_megalink__path(char* out, size_t out_len, const char* name) {
#if defined(__APPLE__)
    if (strlen(name) >= 31) {
        uint64_t hash = 0xcbf29ce484222325ull;
        for (const unsigned char* b = (const unsigned char*)name; *b; b++) {
            hash = (hash ^ *b) * 0x00000100000001b3ull;
        }
        snprintf(out, out_len, "/fr-%016llx", (unsigned long long)hash);
        return;
    }
#endif
    snprintf(out, out_len, "/%s", name);
}

/* ---- Mapping ------------------------------------------------------------------------------ */

#if defined(_WIN32)
/* Maps an existing region; never creates one. */
static inline int ferritron_megalink__map(const char* name, HANDLE* handle, unsigned char** region, size_t* len) {
    char full[96];
    wchar_t wide[96];
    snprintf(full, sizeof full, "Local\\%s", name);
    for (size_t i = 0;; i++) { /* the name is ASCII */
        wide[i] = (wchar_t)(unsigned char)full[i];
        if (!full[i]) break;
    }
    *handle = OpenFileMappingW(FILE_MAP_ALL_ACCESS, FALSE, wide);
    if (!*handle) {
        return GetLastError() == ERROR_FILE_NOT_FOUND ? FERRITRON_MEGALINK_NOT_FOUND : FERRITRON_MEGALINK_ERROR;
    }
    *region = (unsigned char*)MapViewOfFile(*handle, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    if (!*region) {
        CloseHandle(*handle);
        *handle = NULL;
        return FERRITRON_MEGALINK_ERROR;
    }
    MEMORY_BASIC_INFORMATION info;
    *len = VirtualQuery(*region, &info, sizeof info) ? info.RegionSize : 0;
    ferritron_megalink__users_add(*region, 1);
    return FERRITRON_MEGALINK_OK;
}

static inline void ferritron_megalink__unmap(HANDLE* handle, unsigned char** region) {
    if (*region) {
        ferritron_megalink__users_sub_is_last(*region); /* Windows frees it with its last handle */
        UnmapViewOfFile(*region);
    }
    if (*handle) CloseHandle(*handle);
    *region = NULL;
    *handle = NULL;
}
#else
static inline int ferritron_megalink__map(const char* name, char* saved, unsigned char** region, size_t* len) {
    char full[64];
    ferritron_megalink__path(full, sizeof full, name);
    int fd = shm_open(full, O_RDWR, 0600);
    if (fd < 0) {
        return FERRITRON_MEGALINK_NOT_FOUND;
    }
    struct stat st;
    if (fstat(fd, &st) != 0 || st.st_uid != geteuid()) {
        close(fd);
        return FERRITRON_MEGALINK_ERROR; /* another user's region: /dev/shm is shared by every user */
    }
    if (st.st_size < (off_t)FERRITRON_MEGALINK_REGION_HEADER) {
        close(fd);
        return FERRITRON_MEGALINK_NOT_FOUND; /* being created */
    }
    void* p = mmap(NULL, (size_t)st.st_size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    close(fd);
    if (p == MAP_FAILED) {
        return FERRITRON_MEGALINK_ERROR;
    }
    *region = (unsigned char*)p;
    *len = (size_t)st.st_size;
    snprintf(saved, 64, "%s", full);
    ferritron_megalink__users_add(*region, 1);
    return FERRITRON_MEGALINK_OK;
}

static inline void ferritron_megalink__unmap(const char* saved, unsigned char** region, size_t len) {
    if (*region) {
        int last = ferritron_megalink__users_sub_is_last(*region);
        munmap(*region, len);
        if (last) shm_unlink(saved); /* the last user removes the name, as the Rust side does */
    }
    *region = NULL;
}
#endif

static inline ferritron_megalink_control* ferritron_megalink__control(const ferritron_megalink_reader* r) {
    return (ferritron_megalink_control*)(r->control_region + FERRITRON_MEGALINK_REGION_HEADER);
}

/* ---- The reader --------------------------------------------------------------------------- */

/* Lets go of the channel. Safe on a reader that failed to join or was closed. */
static inline void ferritron_megalink_close(ferritron_megalink_reader* r) {
#if defined(_WIN32)
    ferritron_megalink__unmap(&r->ring_handle, &r->ring_region);
    ferritron_megalink__unmap(&r->control_handle, &r->control_region);
#else
    ferritron_megalink__unmap(r->ring_name, &r->ring_region, r->ring_len);
    ferritron_megalink__unmap(r->control_name, &r->control_region, r->control_len);
#endif
}

/* Joins channel `channel` of `namespace` (UTF-8) as a reader that starts at the next record
   written. FERRITRON_MEGALINK_NOT_FOUND while nobody has made the channel. */
static inline int ferritron_megalink_join(ferritron_megalink_reader* r, const char* name_space, const char* channel) {
    memset(r, 0, sizeof *r);
    char name[64];
    const char* key[2] = {name_space, channel};
    ferritron_megalink__name(name, sizeof name, "mega", key, 2);
#if defined(_WIN32)
    int e = ferritron_megalink__map(name, &r->control_handle, &r->control_region, &r->control_len);
#else
    int e = ferritron_megalink__map(name, r->control_name, &r->control_region, &r->control_len);
#endif
    if (e != FERRITRON_MEGALINK_OK) {
        return e;
    }
    if (r->control_len < FERRITRON_MEGALINK_REGION_HEADER + sizeof(ferritron_megalink_control)) {
        ferritron_megalink_close(r);
        return FERRITRON_MEGALINK_INCOMPATIBLE;
    }
    ferritron_megalink_control* c = ferritron_megalink__control(r);
    uint32_t magic = ferritron_megalink__load32_acquire(&c->magic);
    uint64_t capacity = ferritron_megalink__load_acquire(&c->capacity);
    if (magic == 0 || capacity == 0) {
        ferritron_megalink_close(r);
        return FERRITRON_MEGALINK_NOT_FOUND; /* its first user is still setting it up */
    }
    if (magic != FERRITRON_MEGALINK_MAGIC || ferritron_megalink__load32_acquire(&c->version) != FERRITRON_MEGALINK_VERSION ||
        (capacity & (capacity - 1)) != 0 || capacity < FERRITRON_MEGALINK_MIN_CAPACITY || capacity > FERRITRON_MEGALINK_MAX_CAPACITY) {
        ferritron_megalink_close(r);
        return FERRITRON_MEGALINK_INCOMPATIBLE;
    }
    /* The ring's name carries its size. */
    char size[24];
    snprintf(size, sizeof size, "%llu", (unsigned long long)capacity);
    const char* ring_key[3] = {name_space, channel, size};
    ferritron_megalink__name(name, sizeof name, "mega-ring", ring_key, 3);
#if defined(_WIN32)
    e = ferritron_megalink__map(name, &r->ring_handle, &r->ring_region, &r->ring_len);
#else
    e = ferritron_megalink__map(name, r->ring_name, &r->ring_region, &r->ring_len);
#endif
    if (e != FERRITRON_MEGALINK_OK) {
        ferritron_megalink_close(r);
        return e;
    }
    if (r->ring_len < FERRITRON_MEGALINK_REGION_HEADER + capacity) {
        ferritron_megalink_close(r);
        return FERRITRON_MEGALINK_INCOMPATIBLE;
    }
    r->capacity = capacity;
    ferritron_megalink__store_relaxed(&c->reader_beat_ns, ferritron_megalink_now_ns());
    r->cursor = ferritron_megalink__load_acquire(&c->head);
    return FERRITRON_MEGALINK_OK;
}

/* The largest record the channel carries: a buffer this long always fits. */
static inline size_t ferritron_megalink_max_record(const ferritron_megalink_reader* r) {
    return (size_t)(r->capacity / 2 - FERRITRON_MEGALINK_RECORD_HEADER);
}

/* Bytes written that this reader has not read yet. */
static inline size_t ferritron_megalink_pending(const ferritron_megalink_reader* r) {
    uint64_t head = ferritron_megalink__load_acquire(&ferritron_megalink__control(r)->head);
    return head > r->cursor ? (size_t)(head - r->cursor) : 0;
}

/* Whether a writer holds the channel and wrote (or said it is there) within `within_ns`. */
static inline int ferritron_megalink_has_writer(const ferritron_megalink_reader* r, uint64_t within_ns) {
    ferritron_megalink_control* c = ferritron_megalink__control(r);
    if (ferritron_megalink__load_acquire(&c->writer) == 0) return 0;
    uint64_t beat = ferritron_megalink__load_acquire(&c->writer_beat_ns);
    if (beat == 0) return 0;
    uint64_t now = ferritron_megalink_now_ns();
    return (now > beat ? now - beat : 0) <= within_ns;
}

static inline void ferritron_megalink__copy_out(const ferritron_megalink_reader* r, uint64_t pos, unsigned char* out, size_t len) {
    const unsigned char* ring = r->ring_region + FERRITRON_MEGALINK_REGION_HEADER;
    size_t cap = (size_t)r->capacity;
    size_t at = (size_t)(pos & (r->capacity - 1));
    size_t first = len < cap - at ? len : cap - at;
    memcpy(out, ring + at, first);
    memcpy(out + first, ring, len - first);
}

static inline uint64_t ferritron_megalink__record_size(uint64_t len) {
    return (FERRITRON_MEGALINK_RECORD_HEADER + len + 7u) & ~(uint64_t)7u;
}

/* Reads the next record into `out` (`out_len` bytes). Returns 1 and fills `record` when there
   was one, 0 when the reader has caught up, FERRITRON_MEGALINK_TOO_SMALL (record->len = the bytes
   needed) when it does not fit. Never blocks. */
static inline int ferritron_megalink_read(ferritron_megalink_reader* r, void* out, size_t out_len, ferritron_megalink_record* record) {
    ferritron_megalink_control* c = ferritron_megalink__control(r);
    uint64_t capacity = r->capacity;
    uint64_t max_record = capacity / 2 - FERRITRON_MEGALINK_RECORD_HEADER;
    ferritron_megalink__store_relaxed(&c->reader_beat_ns, ferritron_megalink_now_ns());
    for (;;) {
        uint64_t head = ferritron_megalink__load_acquire(&c->head);
        if (r->cursor == head) {
            return 0;
        }
        if (head - r->cursor > capacity || r->cursor > head) {
            r->lost_bytes += head > r->cursor ? head - r->cursor : 0;
            r->cursor = head;
            continue;
        }
        unsigned char h[FERRITRON_MEGALINK_RECORD_HEADER];
        ferritron_megalink__copy_out(r, r->cursor, h, sizeof h);
        uint32_t len, tag;
        uint64_t time_ns, seq;
        memcpy(&len, h, 4); /* little endian, as every supported target */
        memcpy(&tag, h + 4, 4);
        memcpy(&time_ns, h + 8, 8);
        memcpy(&seq, h + 16, 8);
        int fits = len <= out_len;
        int plausible = len <= max_record && r->cursor + ferritron_megalink__record_size(len) <= head;
        if (fits && plausible) {
            ferritron_megalink__copy_out(r, r->cursor + FERRITRON_MEGALINK_RECORD_HEADER, (unsigned char*)out, len);
        }
        /* Were the bytes overwritten while they were copied? */
        ferritron_megalink__fence_acquire();
        if (ferritron_megalink__load_relaxed(&c->reserve) - r->cursor > capacity || !plausible) {
            uint64_t now_head = ferritron_megalink__load_acquire(&c->head);
            r->lost_bytes += now_head > r->cursor ? now_head - r->cursor : 0;
            r->cursor = now_head;
            continue;
        }
        if (!fits) {
            record->len = len;
            return FERRITRON_MEGALINK_TOO_SMALL;
        }
        if (r->has_next_seq && seq > r->next_seq) {
            r->lost_records += seq - r->next_seq;
        }
        r->next_seq = seq + 1;
        r->has_next_seq = 1;
        r->cursor += ferritron_megalink__record_size(len);
        record->tag = tag;
        record->len = len;
        record->time_ns = time_ns;
        record->seq = seq;
        return 1;
    }
}

/* Waits up to `timeout_ms` for a record to read (sleeping 1 ms at a time). 1 when there is one.
   For a reader's own thread. */
static inline int ferritron_megalink_wait(ferritron_megalink_reader* r, uint32_t timeout_ms) {
    ferritron_megalink_control* c = ferritron_megalink__control(r);
    uint64_t start = ferritron_megalink_now_ns();
    for (;;) {
        ferritron_megalink__store_relaxed(&c->reader_beat_ns, ferritron_megalink_now_ns());
        if (ferritron_megalink__load_acquire(&c->head) != r->cursor) return 1;
        if (ferritron_megalink_now_ns() - start >= (uint64_t)timeout_ms * 1000000ull) return 0;
#if defined(_WIN32)
        Sleep(1);
#else
        struct timespec ts = {0, 1000000};
        nanosleep(&ts, NULL);
#endif
    }
}

#ifdef __cplusplus
}
#endif

#endif /* FERRITRON_MEGALINK_H */
