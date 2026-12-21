//! MegaLink on the audio thread: writing and reading a record allocate nothing.
//! Run with `cargo test -p ferritron-core --features alloc-check --test megalink_alloc`.
#![cfg(all(feature = "alloc-check", feature = "megalink", any(windows, unix)))]

use ferritron_core::alloc_check::{AllocGuard, audio_scope};
use ferritron_core::megalink::{MegaLink, as_bytes, as_bytes_mut};

#[global_allocator]
static ALLOC: AllocGuard = AllocGuard;

#[test]
fn writing_and_reading_a_block_allocate_nothing() {
    let link = MegaLink::open(
        &format!("ferritron-test/{}/megalink-alloc", std::process::id()),
        "c",
        1 << 16,
    )
    .unwrap();
    let writer = link.writer().unwrap();
    let mut reader = link.reader();
    let left = [0.25f32; 512];
    let right = [-0.5f32; 512];
    let mut out = [0f32; 1024];
    let ((), count) = audio_scope(|| {
        for _ in 0..1000 {
            assert!(writer.write(1, &[as_bytes(&left), as_bytes(&right)]));
            let record = reader.read(as_bytes_mut(&mut out)).unwrap().unwrap();
            assert_eq!(record.len, 4096);
        }
        writer.touch();
        assert!(writer.has_reader(std::time::Duration::from_secs(1)));
    });
    assert_eq!(count, 0, "MegaLink allocated on the audio thread");
    assert_eq!((out[0], out[1023]), (0.25, -0.5));
}
