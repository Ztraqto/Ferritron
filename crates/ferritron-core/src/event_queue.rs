//! Bounded multiple-producer, single-consumer queue.

use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

struct Slot<T: Copy> {
    sequence: AtomicUsize,
    value: UnsafeCell<MaybeUninit<T>>,
}

pub struct EventQueue<T: Copy> {
    slots: Box<[Slot<T>]>,
    write: AtomicUsize,
    read: AtomicUsize,
}

// SAFETY: slot sequences transfer exclusive access; pop requires a single consumer.
unsafe impl<T: Copy + Send> Sync for EventQueue<T> {}

impl<T: Copy> EventQueue<T> {
    /// Allocates all the slots.
    ///
    /// # Panics
    /// If `capacity` is not a power of two of at least 2.
    pub fn new(capacity: usize) -> Self {
        assert!(capacity >= 2 && capacity.is_power_of_two());
        assert!(capacity <= isize::MAX as usize);
        Self {
            slots: (0..capacity)
                .map(|i| Slot {
                    sequence: AtomicUsize::new(i),
                    value: UnsafeCell::new(MaybeUninit::uninit()),
                })
                .collect(),
            write: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
        }
    }

    /// Fails only when all slots are occupied or reserved.
    pub fn push(&self, value: T) -> Result<(), T> {
        let mut pos = self.write.load(Relaxed);
        loop {
            let slot = &self.slots[pos & (self.slots.len() - 1)];
            let difference = slot.sequence.load(Acquire).wrapping_sub(pos) as isize;
            if difference == 0 {
                match self
                    .write
                    .compare_exchange_weak(pos, pos.wrapping_add(1), Relaxed, Relaxed)
                {
                    Ok(_) => {
                        // SAFETY: the successful reservation owns this slot until publication.
                        unsafe {
                            (*slot.value.get()).write(value);
                        }
                        slot.sequence.store(pos.wrapping_add(1), Release);
                        return Ok(());
                    }
                    Err(next) => pos = next,
                }
            } else if difference < 0 {
                return Err(value);
            } else {
                pos = self.write.load(Relaxed);
            }
        }
    }

    /// Returns None also when the oldest reservation has not been published yet.
    ///
    /// # Safety
    /// Calls to pop must not overlap; transferring the consumer requires synchronization.
    pub unsafe fn pop(&self) -> Option<T> {
        let pos = self.read.load(Relaxed);
        let slot = &self.slots[pos & (self.slots.len() - 1)];
        if slot.sequence.load(Acquire) != pos.wrapping_add(1) {
            return None;
        }
        // SAFETY: acquire observed publication, and the sole consumer owns the slot.
        let value = unsafe { (*slot.value.get()).assume_init_read() };
        slot.sequence
            .store(pos.wrapping_add(self.slots.len()), Release);
        self.read.store(pos.wrapping_add(1), Relaxed);
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pop<T: Copy>(queue: &EventQueue<T>) -> Option<T> {
        // SAFETY: these tests call pop only on their test thread.
        unsafe { queue.pop() }
    }

    #[test]
    fn fifo() {
        let queue = EventQueue::new(4);
        assert_eq!(pop(&queue), None);
        for i in 0..4 {
            assert_eq!(queue.push(i), Ok(()));
        }
        for i in 0..4 {
            assert_eq!(pop(&queue), Some(i));
        }
        assert_eq!(pop(&queue), None);
    }

    #[test]
    fn full_then_reusable() {
        let queue = EventQueue::new(2);
        queue.push(1).unwrap();
        queue.push(2).unwrap();
        assert_eq!(queue.push(3), Err(3));
        assert_eq!(pop(&queue), Some(1));
        queue.push(3).unwrap();
        assert_eq!(pop(&queue), Some(2));
        assert_eq!(pop(&queue), Some(3));
    }

    #[test]
    fn many_laps() {
        let queue = EventQueue::new(2);
        for i in 0..10_000 {
            queue.push(i).unwrap();
            assert_eq!(pop(&queue), Some(i));
        }
    }

    #[test]
    fn sequence_wraparound() {
        let queue = EventQueue::new(2);
        let start = usize::MAX - 1;
        queue.write.store(start, Relaxed);
        queue.read.store(start, Relaxed);
        queue.slots[0].sequence.store(start, Relaxed);
        queue.slots[1].sequence.store(start + 1, Relaxed);
        for i in 0..16 {
            queue.push(i).unwrap();
            assert_eq!(pop(&queue), Some(i));
        }
    }

    #[test]
    fn unpublished_head_preserves_order() {
        let queue = EventQueue::new(2);
        // Reserve the first slot without publishing, as a paused producer would.
        queue.write.store(1, Relaxed);
        queue.push(2).unwrap();
        assert_eq!(pop(&queue), None);
        assert_eq!(queue.push(3), Err(3));
        // SAFETY: this test owns the reserved slot and no producer accesses it.
        unsafe {
            (*queue.slots[0].value.get()).write(1);
        }
        queue.slots[0].sequence.store(1, Release);
        assert_eq!(pop(&queue), Some(1));
        assert_eq!(pop(&queue), Some(2));
    }

    #[test]
    fn multiple_producers() {
        let queue = EventQueue::new(128);
        std::thread::scope(|scope| {
            for writer in 0..4 {
                let queue = &queue;
                scope.spawn(move || {
                    for i in 0..1000 {
                        while queue.push((writer, i)).is_err() {
                            std::thread::yield_now();
                        }
                    }
                });
            }
            let mut next = [0; 4];
            for _ in 0..4000 {
                let (writer, i) = loop {
                    if let Some(value) = pop(&queue) {
                        break value;
                    }
                    std::thread::yield_now();
                };
                assert_eq!(i, next[writer]);
                next[writer] += 1;
            }
            assert_eq!(next, [1000; 4]);
            assert_eq!(pop(&queue), None);
        });
    }
}
