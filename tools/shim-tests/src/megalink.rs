//! Tests of `ferritron_megalink.h`, the C reader of MegaLink channels, compiled as C and as C++
//! and read against the Rust writer: the same records, the same skipping and counting.

use ferritron_core::megalink::{MegaLink, as_bytes, now_ns};
use std::ffi::{CString, c_int, c_void};
use std::time::Duration;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct CRecord {
    tag: u32,
    len: u32,
    time_ns: u64,
    seq: u64,
}

const NOT_FOUND: c_int = -1;
const TOO_SMALL: c_int = -4;

macro_rules! readers {
    ($($prefix:ident),*) => { $( mod $prefix {
        use super::CRecord;
        use std::ffi::{c_char, c_int, c_void};
        unsafe extern "C" {
            #[link_name = concat!(stringify!($prefix), "_ml_join")]
            pub fn join(ns: *const c_char, channel: *const c_char, err: *mut c_int) -> *mut c_void;
            #[link_name = concat!(stringify!($prefix), "_ml_close")]
            pub fn close(r: *mut c_void);
            #[link_name = concat!(stringify!($prefix), "_ml_read")]
            pub fn read(r: *mut c_void, out: *mut u8, len: usize, rec: *mut CRecord) -> c_int;
            #[link_name = concat!(stringify!($prefix), "_ml_wait")]
            pub fn wait(r: *mut c_void, ms: u32) -> c_int;
            #[link_name = concat!(stringify!($prefix), "_ml_max_record")]
            pub fn max_record(r: *const c_void) -> usize;
            #[link_name = concat!(stringify!($prefix), "_ml_pending")]
            pub fn pending(r: *const c_void) -> usize;
            #[link_name = concat!(stringify!($prefix), "_ml_has_writer")]
            pub fn has_writer(r: *const c_void, within_ns: u64) -> c_int;
            #[link_name = concat!(stringify!($prefix), "_ml_lost_records")]
            pub fn lost_records(r: *const c_void) -> u64;
            #[link_name = concat!(stringify!($prefix), "_ml_lost_bytes")]
            pub fn lost_bytes(r: *const c_void) -> u64;
            #[link_name = concat!(stringify!($prefix), "_ml_capacity")]
            pub fn capacity(r: *const c_void) -> u64;
            #[link_name = concat!(stringify!($prefix), "_ml_now_ns")]
            pub fn now_ns() -> u64;
            #[link_name = concat!(stringify!($prefix), "_ml_sizeof_control")]
            pub fn sizeof_control() -> u32;
        }
    } )* };
}
readers!(c, cpp);

#[derive(Clone, Copy, Debug)]
enum Lang {
    C,
    Cpp,
}

const LANGS: [Lang; 2] = [Lang::C, Lang::Cpp];

macro_rules! call {
    ($lang:expr, $f:ident ( $($a:expr),* )) => {
        match $lang { Lang::C => unsafe { c::$f($($a),*) }, Lang::Cpp => unsafe { cpp::$f($($a),*) } }
    };
}

/// One C or C++ reader, closed on drop.
struct CReader {
    ptr: *mut c_void,
    lang: Lang,
}

impl CReader {
    fn join(lang: Lang, ns: &str, channel: &str) -> Result<CReader, c_int> {
        let (ns, channel) = (CString::new(ns).unwrap(), CString::new(channel).unwrap());
        let mut err = 0;
        let ptr = call!(lang, join(ns.as_ptr(), channel.as_ptr(), &mut err));
        if ptr.is_null() {
            Err(err)
        } else {
            Ok(CReader { ptr, lang })
        }
    }

    /// Ok(Some) a record, Ok(None) caught up, Err((code, needed)).
    fn read(&mut self, buf: &mut [u8]) -> Result<Option<CRecord>, (c_int, u32)> {
        let mut rec = CRecord::default();
        match call!(
            self.lang,
            read(self.ptr, buf.as_mut_ptr(), buf.len(), &mut rec)
        ) {
            1 => Ok(Some(rec)),
            0 => Ok(None),
            e => Err((e, rec.len)),
        }
    }

    fn max_record(&self) -> usize {
        call!(self.lang, max_record(self.ptr))
    }
    fn lost_records(&self) -> u64 {
        call!(self.lang, lost_records(self.ptr))
    }
    fn lost_bytes(&self) -> u64 {
        call!(self.lang, lost_bytes(self.ptr))
    }
}

impl Drop for CReader {
    fn drop(&mut self) {
        call!(self.lang, close(self.ptr));
    }
}

fn unique(name: &str) -> String {
    format!("ferritron-test/{}/megalink-c/{name}", std::process::id())
}

fn pattern(seq: u64, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (seq as usize * 31 + i * 7) as u8)
        .collect()
}

#[test]
fn the_control_block_has_the_rust_size() {
    // magic, version, 7 u64 fields and 8 reserved: 128 bytes.
    assert_eq!(unsafe { c::sizeof_control() }, 128);
    assert_eq!(unsafe { cpp::sizeof_control() }, 128);
}

#[test]
fn the_clock_is_the_rust_clock() {
    for lang in LANGS {
        let a = now_ns();
        let b = call!(lang, now_ns());
        let c = now_ns();
        assert!(a <= b && b <= c, "{lang:?}: {a} {b} {c}");
    }
}

#[test]
fn a_channel_nobody_made_is_not_found_and_not_created() {
    for lang in LANGS {
        let ns = unique(&format!("missing-{lang:?}"));
        assert_eq!(CReader::join(lang, &ns, "c").err(), Some(NOT_FOUND));
        // Joining from C must not have made it: Rust still finds no channel.
        assert_eq!(
            MegaLink::join(&ns, "c").err().map(|e| e.kind()),
            Some(std::io::ErrorKind::NotFound)
        );
    }
}

#[test]
fn records_from_the_rust_writer_arrive_in_order_with_tag_time_and_bytes() {
    for lang in LANGS {
        let ns = unique(&format!("order-{lang:?}"));
        let link = MegaLink::open(&ns, "audio", 100_000).unwrap();
        let writer = link.writer().unwrap();
        writer.write(1, &[b"before the reader"]);
        let mut r = CReader::join(lang, &ns, "audio").unwrap();
        assert_eq!(call!(lang, capacity(r.ptr)), 131_072);
        assert_eq!(r.max_record(), link.max_record());
        let mut buf = vec![0u8; r.max_record()];
        assert_eq!(
            r.read(&mut buf),
            Ok(None),
            "starts at the next record written"
        );
        let left = [0.5f32, -0.25, 1.0];
        let right = [0.0f32, 0.75, -1.0];
        let before = now_ns();
        assert!(writer.write(7, &[as_bytes(&left), as_bytes(&right)]));
        assert!(writer.write_at(8, 123, &[b"hello"]));
        let rec = r.read(&mut buf).unwrap().unwrap();
        assert_eq!((rec.tag, rec.len, rec.seq), (7, 24, 1));
        assert!(rec.time_ns >= before && rec.time_ns <= now_ns());
        assert_eq!(&buf[..12], as_bytes(&left));
        assert_eq!(&buf[12..24], as_bytes(&right));
        let rec = r.read(&mut buf).unwrap().unwrap();
        assert_eq!(
            (rec.tag, rec.time_ns, rec.seq, &buf[..rec.len as usize]),
            (8, 123, 2, &b"hello"[..])
        );
        assert_eq!(r.read(&mut buf), Ok(None));
        assert_eq!((r.lost_records(), r.lost_bytes()), (0, 0));
    }
}

#[test]
fn the_ring_wraps_many_times() {
    for lang in LANGS {
        let ns = unique(&format!("wrap-{lang:?}"));
        let link = MegaLink::open(&ns, "c", 4096).unwrap();
        let writer = link.writer().unwrap();
        let mut r = CReader::join(lang, &ns, "c").unwrap();
        let mut buf = vec![0u8; r.max_record()];
        for seq in 0..5_000u64 {
            let len = (seq as usize * 13) % 900;
            assert!(writer.write(1, &[&pattern(seq, len)]));
            let rec = r.read(&mut buf).unwrap().unwrap();
            assert_eq!((rec.seq, rec.len as usize), (seq, len));
            assert_eq!(&buf[..len], &pattern(seq, len)[..]);
        }
        assert_eq!(r.lost_records(), 0);
    }
}

#[test]
fn a_reader_left_behind_skips_ahead_and_counts_like_the_rust_reader() {
    for lang in LANGS {
        let ns = unique(&format!("overrun-{lang:?}"));
        let link = MegaLink::open(&ns, "c", 4096).unwrap();
        let writer = link.writer().unwrap();
        let mut rust = link.reader();
        let mut r = CReader::join(lang, &ns, "c").unwrap();
        let mut buf = vec![0u8; r.max_record()];
        writer.write(0, &[&pattern(0, 100)]);
        assert_eq!(r.read(&mut buf).unwrap().unwrap().seq, 0);
        assert_eq!(rust.read(&mut buf).unwrap().unwrap().seq, 0);
        for seq in 1..200u64 {
            writer.write(0, &[&pattern(seq, 100)]);
        }
        assert_eq!(r.read(&mut buf), Ok(None), "skipped to the newest data");
        assert_eq!(rust.read(&mut buf), Ok(None));
        assert_eq!(r.lost_bytes(), rust.lost_bytes());
        writer.write(0, &[&pattern(200, 100)]);
        let rec = r.read(&mut buf).unwrap().unwrap();
        assert_eq!(rec.seq, 200);
        assert_eq!(&buf[..100], &pattern(200, 100)[..]);
        rust.read(&mut buf).unwrap().unwrap();
        assert_eq!(r.lost_records(), 199);
        assert_eq!(r.lost_records(), rust.lost_records());
    }
}

#[test]
fn a_small_buffer_keeps_the_record_next() {
    for lang in LANGS {
        let ns = unique(&format!("small-{lang:?}"));
        let link = MegaLink::open(&ns, "c", 4096).unwrap();
        let writer = link.writer().unwrap();
        let mut r = CReader::join(lang, &ns, "c").unwrap();
        writer.write(3, &[&[9u8; 40]]);
        assert_eq!(r.read(&mut [0u8; 8]), Err((TOO_SMALL, 40)));
        let mut big = [0u8; 64];
        let rec = r.read(&mut big).unwrap().unwrap();
        assert_eq!((rec.tag, rec.len, big[39]), (3, 40, 9));
    }
}

#[test]
fn a_c_reader_never_sees_a_torn_record() {
    for lang in LANGS {
        let ns = unique(&format!("torn-{lang:?}"));
        let link = MegaLink::open(&ns, "c", 8192).unwrap();
        let writer = link.writer().unwrap();
        let mut r = CReader::join(lang, &ns, "c").unwrap();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let thread = {
            let done = done.clone();
            std::thread::spawn(move || {
                for seq in 0..200_000u64 {
                    let len = 64 + (seq as usize * 37) % 1500;
                    writer.write(seq as u32, &[&pattern(seq, len)]);
                }
                done.store(true, std::sync::atomic::Ordering::Release);
            })
        };
        let mut buf = vec![0u8; r.max_record()];
        let mut read = 0u64;
        while !done.load(std::sync::atomic::Ordering::Acquire) || call!(lang, pending(r.ptr)) > 0 {
            if let Ok(Some(rec)) = r.read(&mut buf) {
                assert_eq!(rec.tag as u64, rec.seq);
                assert_eq!(
                    &buf[..rec.len as usize],
                    &pattern(rec.seq, rec.len as usize)[..],
                    "{lang:?}: record {} was torn",
                    rec.seq
                );
                read += 1;
            }
        }
        thread.join().unwrap();
        assert!(read > 0);
        assert!(read + r.lost_records() <= 200_000);
    }
}

#[test]
fn the_writer_sees_the_c_reader_and_the_c_reader_sees_the_writer() {
    for lang in LANGS {
        let ns = unique(&format!("presence-{lang:?}"));
        let link = MegaLink::open(&ns, "c", 4096).unwrap();
        let r = CReader::join(lang, &ns, "c").unwrap();
        let second = Duration::from_secs(1).as_nanos() as u64;
        assert_eq!(call!(lang, has_writer(r.ptr, second)), 0);
        let writer = link.writer().unwrap();
        assert_eq!(call!(lang, has_writer(r.ptr, second)), 1);
        assert!(
            writer.has_reader(Duration::from_secs(1)),
            "joining counts as looking"
        );
        assert_eq!(call!(lang, wait(r.ptr, 5)), 0);
        writer.write(0, &[]);
        assert_eq!(call!(lang, wait(r.ptr, 5)), 1);
        drop(writer);
        assert_eq!(call!(lang, has_writer(r.ptr, second)), 0);
    }
}

/// Child side of `records_cross_process_boundaries` (does nothing unless started by it).
#[test]
fn child_writer() {
    let Ok(namespace) = std::env::var("FERRITRON_MEGALINK_C_CHILD") else {
        return;
    };
    let link = MegaLink::open(&namespace, "x", 1 << 16).unwrap();
    let writer = link.writer().unwrap();
    for seq in 0..2_000u64 {
        writer.write(42, &[&pattern(seq, 1000)]);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn records_cross_process_boundaries() {
    for lang in LANGS {
        let namespace = unique(&format!("process-{lang:?}"));
        // Made here first, so the channel exists while the child runs.
        let _keep = MegaLink::open(&namespace, "x", 1 << 16).unwrap();
        let mut r = CReader::join(lang, &namespace, "x").unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "megalink::child_writer", "--quiet"])
            .env("FERRITRON_MEGALINK_C_CHILD", &namespace)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut buf = vec![0u8; r.max_record()];
        let start = std::time::Instant::now();
        let mut seen = 0;
        while start.elapsed() < Duration::from_secs(10) && seen < 50 {
            if call!(lang, wait(r.ptr, 50)) == 1
                && let Ok(Some(rec)) = r.read(&mut buf)
            {
                assert_eq!(rec.tag, 42);
                assert_eq!(&buf[..rec.len as usize], &pattern(rec.seq, 1000)[..]);
                seen += 1;
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(
            seen, 50,
            "{lang:?}: records from the other process did not arrive"
        );
    }
}
