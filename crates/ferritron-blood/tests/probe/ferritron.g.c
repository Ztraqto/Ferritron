/* SPDX-License-Identifier: MIT OR Apache-2.0
   Blood has no globals or atomic operations on raw pointers. The host and audio
   threads share aligned 64-bit words in calloc memory. */
typedef unsigned long long Word;
Word ferritron_blood_shared[6];
_Static_assert(__atomic_always_lock_free(sizeof(Word), 0), "lock-free words required");

Word ferritron_blood_load(Word *base, Word index) {
    return __atomic_load_n(base + index, __ATOMIC_ACQUIRE);
}
void ferritron_blood_store(Word *base, Word index, Word value) {
    __atomic_store_n(base + index, value, __ATOMIC_RELEASE);
}
