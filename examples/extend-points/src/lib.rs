//! The extension points a product builds its own checks on (performance plan 4.2, PX-1 .. PX-10):
//! `admit` before the first instance, a hook around every block, room in the binary for data
//! written after linking, work in the background, and `halt`.

use ferritron::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};

static BEFORE: AtomicU32 = AtomicU32::new(0);
static AFTER: AtomicU32 = AtomicU32::new(0);
static ADMITS: AtomicU32 = AtomicU32::new(0);

// 32 bytes a tool may write after linking (`[build] post_link`); zeros until then.
ferritron::reserve_blob!(pub TABLE, 32);

static HOOK: ferritron::BlockHook = ferritron::BlockHook {
    before: |_info| {
        BEFORE.fetch_add(1, Ordering::Relaxed);
    },
    after: |info| {
        AFTER.fetch_add(1, Ordering::Relaxed);
        // A hook may change what goes out: here, the first sample of each channel is marked.
        for c in 0..info.num_channels() {
            if let Some(first) = info.channel(c).and_then(|ch| ch.first_mut()) {
                *first = 0.25;
            }
        }
    },
};

#[derive(Default)]
struct ExtendPoints;

#[ferritron::plugin]
impl Process for ExtendPoints {
    fn admit(info: &ferritron::AdmitInfo) -> bool {
        ADMITS.fetch_add(1, Ordering::Relaxed);
        ferritron::set_block_hook(&HOOK);
        info.plugin_id == "dev.ferritron.examples.extend-points"
    }

    fn process(&mut self, ctx: &mut Context) {
        let gain = db_to_gain(ctx.params().gain.value());
        ctx.io().for_each_sample(|s| *s *= gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritron::testing::Harness;

    /// One test: the points are process-wide, and `halt` is for good.
    #[test]
    fn admit_hook_blob_background_and_halt() {
        let mut a = Harness::<ExtendPoints>::new(48_000.0, 64);
        let _b = Harness::<ExtendPoints>::new(48_000.0, 64);
        assert_eq!(
            ADMITS.load(Ordering::Relaxed),
            1,
            "admit is asked once per process"
        );

        let mut l = vec![1.0f32; 64];
        let mut r = vec![1.0f32; 64];
        assert!(a.process(&mut [&mut l, &mut r]));
        assert_eq!(
            (
                BEFORE.load(Ordering::Relaxed),
                AFTER.load(Ordering::Relaxed)
            ),
            (1, 1)
        );
        assert_eq!(
            (l[0], l[1], r[0]),
            (0.25, 1.0, 0.25),
            "the hook sees the output after process"
        );

        assert_eq!(TABLE.bytes(), &[0u8; 32]);
        assert!(!ferritron::module::sections().is_empty());

        let (tx, rx) = std::sync::mpsc::channel();
        let ms = std::time::Duration::from_millis;
        ferritron::background::schedule(ms(5)..=ms(15), move || {
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .expect("background work runs");
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .expect("and runs again");

        ferritron::halt();
        let mut l = vec![1.0f32; 64];
        let mut r = vec![1.0f32; 64];
        let _ = a.process(&mut [&mut l, &mut r]);
        assert!(ferritron::halted());
        assert_eq!(
            AFTER.load(Ordering::Relaxed),
            1,
            "a halted plugin does not run, and neither does the hook"
        );
    }
}
