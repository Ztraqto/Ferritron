//! The plugin's own log, kept in memory: what Ferritron reports while the plugin runs (the
//! editor's graphics falling back to the CPU, a lost GPU device, a panic caught in the plugin's
//! code), so that a diagnostic report can include it (`ferritron::diag`). Each message also goes
//! to stderr, as before.
//!
//! The last [`CAPACITY`] lines of the process are kept, each at most [`LINE_MAX`] bytes. Writing
//! takes a lock: call it from any thread but the audio thread (a panic caught on the audio thread
//! is recorded only if the lock is free at once). Like the rest of a report, nothing here should
//! name the user or the computer: messages say what happened, not where files are.

use std::collections::VecDeque;
use std::fmt::Display;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Lines kept (the oldest go first).
pub const CAPACITY: usize = 400;
/// The longest line kept, in bytes (longer ones are cut).
pub const LINE_MAX: usize = 600;

/// One message.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds since the first message of the process.
    pub at: f64,
    /// What wrote it: "gpu-view", "panic", or a plugin's own name.
    pub source: String,
    pub message: String,
}

impl Line {
    /// `+12.345 s [source] message`.
    pub fn text(&self) -> String {
        format!("+{:.3} s [{}] {}", self.at, self.source, self.message)
    }
}

struct Log {
    start: Instant,
    /// The wall clock at `start`, seconds since 1970 (UTC).
    start_unix: u64,
    lines: VecDeque<Line>,
    /// Lines dropped because the log was full.
    dropped: u64,
}

fn log() -> &'static Mutex<Log> {
    static LOG: OnceLock<Mutex<Log>> = OnceLock::new();
    LOG.get_or_init(|| {
        let start_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Mutex::new(Log {
            start: Instant::now(),
            start_unix,
            lines: VecDeque::new(),
            dropped: 0,
        })
    })
}

fn cut(mut s: String) -> String {
    if s.len() > LINE_MAX {
        let mut end = LINE_MAX;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
        s.push('…');
    }
    s
}

fn push(log: &mut Log, source: &str, message: String) {
    let at = log.start.elapsed().as_secs_f64();
    if log.lines.len() >= CAPACITY {
        log.lines.pop_front();
        log.dropped += 1;
    }
    log.lines.push_back(Line {
        at,
        source: cut(source.to_string()),
        message: cut(message),
    });
}

/// Records a message from `source` and prints it to stderr (`ferritron-<source>: message`).
pub fn write(source: &str, message: impl Display) {
    let message = message.to_string();
    eprintln!("ferritron-{source}: {message}");
    push(
        &mut log().lock().unwrap_or_else(PoisonError::into_inner),
        source,
        message,
    );
}

/// Records a message without printing it (for messages printed elsewhere already).
pub fn record(source: &str, message: impl Display) {
    push(
        &mut log().lock().unwrap_or_else(PoisonError::into_inner),
        source,
        message.to_string(),
    );
}

/// Records a panic caught by Ferritron (its message, when it has one). Never waits for the
/// lock: on the audio thread a busy log loses the line rather than block.
pub(crate) fn panic_caught(payload: &(dyn std::any::Any + Send)) {
    let message = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".into());
    if let Ok(mut log) = log().try_lock() {
        push(
            &mut log,
            "panic",
            format!("caught in the plugin's code: {message}"),
        );
    }
}

/// The lines kept, oldest first.
pub fn lines() -> Vec<Line> {
    log()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .lines
        .iter()
        .cloned()
        .collect()
}

/// When the log started (seconds since 1970, UTC) and how many lines it has dropped.
pub fn started_and_dropped() -> (u64, u64) {
    let log = log().lock().unwrap_or_else(PoisonError::into_inner);
    (log.start_unix, log.dropped)
}

/// The lines as text, one per line (empty when nothing was logged).
pub fn text() -> String {
    lines()
        .iter()
        .map(Line::text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Records a message: `ferritron_core::log!("gpu-view", "the GPU is {}", state)`.
#[macro_export]
macro_rules! log {
    ($source:expr, $($arg:tt)*) => {
        $crate::log::write($source, ::std::format_args!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_kept_cut_and_limited() {
        write("test", "first");
        let long = "x".repeat(LINE_MAX * 2);
        record("test", &long);
        let lines = lines();
        let mine: Vec<_> = lines.iter().filter(|l| l.source == "test").collect();
        assert!(mine.iter().any(|l| l.message == "first"));
        assert!(
            mine.iter()
                .any(|l| l.message.len() <= LINE_MAX + '…'.len_utf8() && l.message.ends_with('…'))
        );
        for i in 0..CAPACITY + 5 {
            record("fill", i);
        }
        assert_eq!(super::lines().len(), CAPACITY);
        assert!(started_and_dropped().1 >= 5);
        assert!(text().contains("[fill]"));
    }

    #[test]
    fn a_caught_panic_is_recorded() {
        let payload: Box<dyn std::any::Any + Send> = Box::new("boom in the test");
        panic_caught(&*payload);
        assert!(
            lines()
                .iter()
                .any(|l| l.source == "panic" && l.message.contains("boom in the test"))
        );
    }
}
