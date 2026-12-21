//! One Ferritron thread for the process's periodic work (performance plan ID-1..ID-4): the
//! notifications of formats without a main-thread poll (`InstanceHandle::notify`) and the
//! instance watches (`instances_watch`). It used to be two threads that woke every 20 and 30 ms
//! for ever; now it looks every 30 ms only while it has something to look for, and otherwise
//! sleeps until woken (0 wake-ups while the host is idle).
//!
//! - Other threads wake it ([`wake`]): a watch was made, a notification was queued, an
//!   instance event happened.
//! - The audio thread cannot wait for anything but may unpark (as `parallel` does): each block
//!   and each parameter move counts itself in its instance ([`activity`]), and only when the
//!   pump has gone to sleep does one wake it, once. When no block came during a round, audio has stopped and the
//!   pump sleeps: nothing can come from an audio thread that does not run.
//! - With nobody to serve (no watch, no notify handler), it sleeps and audio does not wake it.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::thread::Thread;
use std::time::Duration;

/// How often it looks while audio runs or work waits.
const PERIOD: Duration = Duration::from_millis(30);

const RUNNING: u8 = 0;
/// Asleep; a block or [`wake`] wakes it.
const SLEEPING: u8 = 1;
/// Asleep with nobody to serve; only [`wake`] wakes it.
const DORMANT: u8 = 2;

static STATE: AtomicU8 = AtomicU8::new(RUNNING);
static WOKEN: AtomicBool = AtomicBool::new(false);
static THREAD: OnceLock<Thread> = OnceLock::new();
/// Rounds done (S16: 0 while audio is stopped).
static ROUNDS: AtomicU64 = AtomicU64::new(0);
/// Somebody set a notify handler (the fallback delivery may be needed).
static NOTIFY_USERS: AtomicBool = AtomicBool::new(false);

/// Any thread but the audio thread (allowed there too: at most one unpark per sleep).
pub(crate) fn wake() {
    WOKEN.store(true, Ordering::SeqCst);
    if STATE.swap(RUNNING, Ordering::SeqCst) != RUNNING
        && let Some(t) = THREAD.get()
    {
        t.unpark();
    }
}

/// Any thread, the audio thread included, after an instance counted a block or a parameter move
/// (`instance::activity_total`): wakes the pump only if it sleeps waiting for that (one unpark
/// when audio starts again; a load and nothing else otherwise).
#[inline]
pub(crate) fn activity() {
    if STATE.load(Ordering::SeqCst) == SLEEPING
        && STATE
            .compare_exchange(SLEEPING, RUNNING, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
        && let Some(t) = THREAD.get()
    {
        t.unpark();
    }
}

/// A notify handler was set: the pump may have to deliver for formats that do not poll.
pub(crate) fn notify_user() {
    NOTIFY_USERS.store(true, Ordering::SeqCst);
    start();
    wake();
}

/// Rounds the pump has done since the process started (measurement S16, tests).
#[doc(hidden)]
pub fn rounds() -> u64 {
    ROUNDS.load(Ordering::Relaxed)
}

/// Starts the thread (once).
pub(crate) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        #[cfg(not(target_family = "wasm"))]
        {
            // The thread never ends: keep this code loaded, or no thread is started.
            if !crate::os_module::pin_current_module() {
                return;
            }
            if let Ok(handle) = std::thread::Builder::new()
                .name(crate::util::thread_name("ferritron-pump", "fr-p"))
                .spawn(serve)
            {
                let _ = THREAD.set(handle.thread().clone());
            }
        }
    });
}

#[cfg_attr(target_family = "wasm", allow(dead_code))]
fn serve() {
    let mut watch = crate::watch::Seen::default();
    let mut blocks = 0u64;
    loop {
        ROUNDS.fetch_add(1, Ordering::Relaxed);
        WOKEN.store(false, Ordering::SeqCst);
        let watching = crate::watch::pass(&mut watch);
        let notifying = NOTIFY_USERS.load(Ordering::SeqCst);
        let waiting = notifying && crate::instance::notify_pass();
        // Background work (PX-7): due tasks run now; the next one bounds every sleep below.
        let due = crate::extend::background::run_due();
        if !watching && !notifying {
            // Nobody to serve: sleep until somebody comes (`wake`) or a task is due.
            STATE.store(DORMANT, Ordering::SeqCst);
            if !WOKEN.load(Ordering::SeqCst) {
                park_until_running(due);
            }
            STATE.store(RUNNING, Ordering::SeqCst);
            continue;
        }
        let now = crate::instance::activity_total();
        let audio = now != blocks;
        blocks = now;
        if audio || waiting {
            std::thread::park_timeout(due.map_or(PERIOD, |d| {
                d.saturating_duration_since(std::time::Instant::now())
                    .min(PERIOD)
            }));
            continue;
        }
        // Audio has stopped and nothing waits: sleep until a block or `wake`. Blocks counted
        // after the look above see SLEEPING and wake us (both sides are SeqCst).
        STATE.store(SLEEPING, Ordering::SeqCst);
        if crate::instance::activity_total() != blocks || WOKEN.load(Ordering::SeqCst) {
            STATE.store(RUNNING, Ordering::SeqCst);
            continue;
        }
        park_until_running(due);
        STATE.store(RUNNING, Ordering::SeqCst);
    }
}

/// Parks until another thread set the state back to RUNNING (spurious wake-ups go back to sleep),
/// or until `due` (a background task).
fn park_until_running(due: Option<std::time::Instant>) {
    while STATE.load(Ordering::SeqCst) != RUNNING {
        match due {
            Some(due) => {
                let now = std::time::Instant::now();
                if now >= due {
                    return;
                }
                std::thread::park_timeout(due - now);
            }
            None => std::thread::park(),
        }
    }
}
