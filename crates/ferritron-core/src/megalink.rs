//! Ferritron MegaLink: streams of data between plugins, apps and processes,
//! where [`DirectLink`](crate::directlink) carries only small values (64
//! floats a port). Audio for a recorder, an analyzer in another process,
//! blocks of samples for a companion app: anything that is a stream of
//! records.
//!
//! A **channel** is named like a DirectLink channel (a namespace and a
//! channel name) and holds one ring of named shared memory, so it works
//! between plugin libraries and between processes, and the operating system
//! frees it with its last user. On a channel:
//!
//! - one [`Writer`] appends **records** (a tag, a time stamp, a sequence
//!   number and up to [`Writer::max_record`] bytes). Writing never blocks,
//!   locks or allocates, so it is safe on the audio thread. A record can be
//!   gathered from several slices (the planar channels of a block) without
//!   copying them together first;
//! - any number of [`Reader`]s follow the stream, each at its own pace. The
//!   writer never waits for them: a reader that falls more than the ring's
//!   capacity behind loses the oldest records and is told how many, and it
//!   never sees a torn record;
//! - time stamps come from one monotonic clock shared by every process of
//!   the machine ([`now_ns`]), so a record can be placed against other
//!   events (video frames, MIDI) in another process;
//! - the writer can ask whether anyone reads ([`Writer::has_reader`]) and skip
//!   work when nobody does; a reader can ask whether a writer is there.
//!
//! Programs in C or C++ read channels with `include/ferritron_megalink.h`
//! (the reader side only). Its layout is the format `FML1` below: changing
//! [`Control`] or the record header means a new magic and version.
//!
//! ```ignore
//! // Plugin (activate): 1 MiB is about 2.7 s of stereo f32 at 48 kHz.
//! let link = MegaLink::open("com.example.recorder", "take 1", 1 << 20)?;
//! let writer = link.writer().expect("another writer holds the channel");
//! // Audio thread: the block's two channels as one record.
//! writer.write(TAG_AUDIO, &[as_bytes(left), as_bytes(right)]);
//!
//! // Recorder process:
//! let mut reader = MegaLink::join("com.example.recorder", "take 1")?.reader();
//! let mut buf = vec![0u8; reader.max_record()];
//! while let Ok(Some(record)) = reader.read(&mut buf) { /* record.time_ns, &buf[..record.len] */ }
//! ```

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};
use std::time::{Duration, Instant};

/// The smallest ring (bytes). Smaller requests are rounded up.
pub const MIN_CAPACITY: usize = 4 << 10;
/// The largest ring (bytes).
pub const MAX_CAPACITY: usize = 1 << 30;
/// Bytes in front of each record in the ring.
pub const RECORD_HEADER: usize = 24;
const ALIGN: usize = 8;
const MAGIC: u32 = u32::from_le_bytes(*b"FML1");
const VERSION: u32 = 1;

/// The channel's shared state, in its own small region (the ring's size is
/// fixed by the first user, and others learn it here).
#[repr(C)]
struct Control {
    magic: AtomicU32,
    version: AtomicU32,
    /// Ring bytes, a power of two; 0 until the first user sets it.
    capacity: AtomicU64,
    /// The writer's token (process id in the high half); 0 = none.
    writer: AtomicU64,
    /// When the writer last wrote or said it is there.
    writer_beat_ns: AtomicU64,
    /// When a reader last looked.
    reader_beat_ns: AtomicU64,
    /// End of the record being written. Stored before its bytes, so a
    /// reader can tell whether the bytes it copied were overwritten.
    reserve: AtomicU64,
    /// End of the last complete record. Positions only grow.
    head: AtomicU64,
    /// Records written so far (the next record's sequence number).
    records: AtomicU64,
    _reserved: [u64; 8],
}

struct Inner {
    control: crate::shmem::Mapping,
    ring: crate::shmem::Mapping,
    capacity: usize,
}

impl Inner {
    fn control(&self) -> &Control {
        unsafe { &*(self.control.data() as *const Control) }
    }

    /// Copies `bytes` into the ring at stream position `pos`, wrapping.
    fn copy_in(&self, pos: u64, bytes: &[u8]) {
        let mask = self.capacity - 1;
        let at = pos as usize & mask;
        let first = bytes.len().min(self.capacity - at);
        // SAFETY: both ranges lie inside the mapped ring; the ring is shared
        // memory that readers validate after copying (see `Reader::read`).
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.ring.data().add(at), first);
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr().add(first),
                self.ring.data(),
                bytes.len() - first,
            );
        }
    }

    /// Copies from the ring at stream position `pos` into `out`, wrapping.
    fn copy_out(&self, pos: u64, out: &mut [u8]) {
        let mask = self.capacity - 1;
        let at = pos as usize & mask;
        let first = out.len().min(self.capacity - at);
        // SAFETY: as in `copy_in`.
        unsafe {
            std::ptr::copy_nonoverlapping(self.ring.data().add(at), out.as_mut_ptr(), first);
            std::ptr::copy_nonoverlapping(
                self.ring.data(),
                out.as_mut_ptr().add(first),
                out.len() - first,
            );
        }
    }
}

/// An open channel. Cheap to clone.
#[derive(Clone)]
pub struct MegaLink {
    inner: Arc<Inner>,
    channel: String,
}

/// The one writer of a channel. Writing is real-time safe. Dropping it lets
/// another writer take the channel.
pub struct Writer {
    inner: Arc<Inner>,
    token: u64,
}

/// One reader's place in the stream. Each reader has its own; reading is
/// lock-free and allocates nothing.
pub struct Reader {
    inner: Arc<Inner>,
    cursor: u64,
    next_seq: u64,
    pending_loss: u64,
    lost_records: u64,
    lost_bytes: u64,
}

/// What [`Reader::read`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    /// The writer's tag (what kind of record this is).
    pub tag: u32,
    /// Bytes written into the caller's buffer.
    pub len: usize,
    /// When it was written, on the clock of [`now_ns`] (or the writer's own
    /// stamp, [`Writer::write_at`]).
    pub time_ns: u64,
    /// Its number in the stream, counting from 0. A gap means records were
    /// lost (see [`Reader::lost_records`]).
    pub seq: u64,
}

/// Why [`Reader::read`] returned no record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// The next record has `needed` bytes, more than the buffer holds. The
    /// record stays next.
    TooSmall { needed: usize },
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::TooSmall { needed } => write!(
                f,
                "the record has {needed} bytes, more than the buffer holds"
            ),
        }
    }
}

impl std::error::Error for ReadError {}

impl MegaLink {
    /// Joins channel `channel` of `namespace`, creating it with a ring of
    /// `capacity` bytes (rounded up to a power of two, at least
    /// [`MIN_CAPACITY`]) if this is its first user. A channel that exists
    /// keeps the capacity it was made with ([`capacity`](Self::capacity)).
    /// Call off the audio thread.
    pub fn open(namespace: &str, channel: &str, capacity: usize) -> std::io::Result<MegaLink> {
        if capacity > MAX_CAPACITY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a MegaLink ring holds at most 1 GiB",
            ));
        }
        let capacity = capacity.max(MIN_CAPACITY).next_power_of_two();
        for delay in [1, 4, 16] {
            match Self::connect(namespace, channel, capacity) {
                Err(error) if matches!(error.kind(), std::io::ErrorKind::Interrupted
                    | std::io::ErrorKind::WouldBlock | std::io::ErrorKind::NotFound) => {
                    std::thread::sleep(Duration::from_millis(delay));
                }
                result => return result,
            }
        }
        Self::connect(namespace, channel, capacity)
    }

    /// Joins a channel someone else made, with the capacity they chose.
    /// `NotFound` if nobody has made it yet.
    pub fn join(namespace: &str, channel: &str) -> std::io::Result<MegaLink> {
        Self::connect(namespace, channel, 0)
    }

    fn connect(namespace: &str, channel: &str, wanted: usize) -> std::io::Result<MegaLink> {
        let key = format!("{namespace}\u{1f}{channel}");
        let control = crate::shmem::Mapping::open(
            &crate::shmem::name_for("mega", &key),
            size_of::<Control>(),
        )?;
        let c = unsafe { &*(control.data() as *const Control) };
        if !crate::shmem::compatible(&c.magic, &c.version, MAGIC, VERSION) {
            return Err(std::io::Error::other(
                "the channel was created by an incompatible MegaLink version",
            ));
        }
        // The first user sets the size; everyone else takes it.
        let capacity =
            match c
                .capacity
                .compare_exchange(0, wanted as u64, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => wanted,
                Err(existing) => existing as usize,
            };
        if capacity == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no MegaLink channel with this name yet",
            ));
        }
        if !capacity.is_power_of_two() || !(MIN_CAPACITY..=MAX_CAPACITY).contains(&capacity) {
            return Err(std::io::Error::other(
                "the channel has a damaged MegaLink header",
            ));
        }
        // The ring's name carries its size, so every mapping of it has the same length.
        let ring = crate::shmem::Mapping::open(
            &crate::shmem::name_for("mega-ring", &format!("{key}\u{1f}{capacity}")),
            capacity,
        )?;
        Ok(MegaLink {
            inner: Arc::new(Inner {
                control,
                ring,
                capacity,
            }),
            channel: channel.to_string(),
        })
    }

    pub fn channel(&self) -> &str {
        &self.channel
    }

    /// The ring's size in bytes.
    pub fn capacity(&self) -> usize {
        self.inner.capacity
    }

    /// The largest record the channel carries (payload bytes).
    pub fn max_record(&self) -> usize {
        max_record(self.inner.capacity)
    }

    /// Becomes the channel's writer. None while another writer holds it (in
    /// this or another process that still runs). A writer whose process
    /// ended without letting go (a crash) is replaced. Call off the audio
    /// thread.
    pub fn writer(&self) -> Option<Writer> {
        let c = self.inner.control();
        let token = new_token();
        loop {
            let current = c.writer.load(Ordering::Acquire);
            if current != 0 && process_alive((current >> 32) as u32) {
                return None;
            }
            if c.writer
                .compare_exchange(current, token, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                // A writer that died mid-record left `reserve` past `head`: start at the last
                // complete record.
                c.reserve
                    .store(c.head.load(Ordering::Acquire), Ordering::Release);
                c.writer_beat_ns.store(now_ns(), Ordering::Release);
                return Some(Writer {
                    inner: self.inner.clone(),
                    token,
                });
            }
        }
    }

    /// A reader that starts at the next record written (it does not see
    /// what was written before).
    pub fn reader(&self) -> Reader {
        let c = self.inner.control();
        c.reader_beat_ns.store(now_ns(), Ordering::Relaxed);
        // The writer publishes the record count before the head. A write in flight
        // may make the count one ahead, so a byte overrun also sets a lower bound.
        let cursor = c.head.load(Ordering::Acquire);
        let next_seq = c.records.load(Ordering::Acquire);
        Reader {
            inner: self.inner.clone(),
            cursor,
            next_seq,
            pending_loss: 0,
            lost_records: 0,
            lost_bytes: 0,
        }
    }

    /// Whether a writer holds the channel and wrote (or [touched](Writer::touch))
    /// within `within`. `Duration::MAX` also checks the owning process and must
    /// only be used off the audio thread.
    pub fn has_writer(&self, within: Duration) -> bool {
        let c = self.inner.control();
        let token = c.writer.load(Ordering::Acquire);
        token != 0 && age(c.writer_beat_ns.load(Ordering::Acquire)) <= within
            && (within != Duration::MAX || process_alive((token >> 32) as u32))
    }
}

impl Writer {
    /// The largest record this channel carries (payload bytes).
    pub fn max_record(&self) -> usize {
        max_record(self.inner.capacity)
    }

    /// Appends one record made of `parts` (written one after another),
    /// stamped with [`now_ns`]. Never blocks, locks or allocates. False if the
    /// record is larger than [`max_record`](Self::max_record) or this writer
    /// lost the channel (it was replaced after it looked dead).
    pub fn write(&self, tag: u32, parts: &[&[u8]]) -> bool {
        self.write_at(tag, now_ns(), parts)
    }

    /// [`write`](Self::write) with the writer's own time stamp (for
    /// example the time a block's first sample was played).
    pub fn write_at(&self, tag: u32, time_ns: u64, parts: &[&[u8]]) -> bool {
        let inner = &*self.inner;
        let c = inner.control();
        let len: usize = parts.iter().map(|p| p.len()).sum();
        if len > max_record(inner.capacity) || c.writer.load(Ordering::Relaxed) != self.token {
            return false;
        }
        let start = c.head.load(Ordering::Relaxed); // only the writer moves it
        let end = start + record_size(len) as u64;
        // Readers learn which bytes are about to change before they change.
        c.reserve.store(end, Ordering::Relaxed);
        fence(Ordering::Release);
        let seq = c.records.load(Ordering::Relaxed);
        let mut header = [0u8; RECORD_HEADER];
        header[0..4].copy_from_slice(&(len as u32).to_le_bytes());
        header[4..8].copy_from_slice(&tag.to_le_bytes());
        header[8..16].copy_from_slice(&time_ns.to_le_bytes());
        header[16..24].copy_from_slice(&seq.to_le_bytes());
        inner.copy_in(start, &header);
        let mut at = start + RECORD_HEADER as u64;
        for part in parts {
            inner.copy_in(at, part);
            at += part.len() as u64;
        }
        c.records.store(seq + 1, Ordering::Relaxed);
        c.writer_beat_ns.store(now_ns(), Ordering::Relaxed);
        c.head.store(end, Ordering::Release);
        true
    }

    /// Tells readers the writer is still there without writing (for example
    /// while the host is stopped).
    pub fn touch(&self) {
        self.inner
            .control()
            .writer_beat_ns
            .store(now_ns(), Ordering::Relaxed);
    }

    /// Whether a reader looked within `within`. A writer can skip work when
    /// nobody reads.
    pub fn has_reader(&self, within: Duration) -> bool {
        age(self.inner.control().reader_beat_ns.load(Ordering::Relaxed)) <= within
    }

    /// Whether this writer still holds the channel.
    pub fn is_current(&self) -> bool {
        self.inner.control().writer.load(Ordering::Acquire) == self.token
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.inner.control().writer.compare_exchange(
            self.token,
            0,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

impl Reader {
    /// The largest record this channel carries: a buffer this long always
    /// fits.
    pub fn max_record(&self) -> usize {
        max_record(self.inner.capacity)
    }

    /// Reads the next record into `out`. `Ok(None)` when the reader has
    /// caught up. When the writer got more than the ring's capacity ahead,
    /// the reader skips to the newest data and counts what it lost
    /// ([`lost_records`](Self::lost_records)); it never returns a torn record.
    pub fn read(&mut self, out: &mut [u8]) -> Result<Option<Record>, ReadError> {
        self.inner.control().reader_beat_ns.store(now_ns(), Ordering::Relaxed);
        loop {
            let inner = &*self.inner;
            let c = inner.control();
            let capacity = inner.capacity as u64;
            let head = c.head.load(Ordering::Acquire);
            if self.cursor == head {
                return Ok(None);
            }
            if head.wrapping_sub(self.cursor) > capacity || self.cursor > head {
                self.skip_overrun(head);
                continue;
            }
            let mut header = [0u8; RECORD_HEADER];
            inner.copy_out(self.cursor, &mut header);
            let len = u32::from_le_bytes(header[0..4].try_into().unwrap()) as usize;
            let tag = u32::from_le_bytes(header[4..8].try_into().unwrap());
            let time_ns = u64::from_le_bytes(header[8..16].try_into().unwrap());
            let seq = u64::from_le_bytes(header[16..24].try_into().unwrap());
            let fits = len <= out.len();
            let plausible =
                len <= max_record(inner.capacity) && self.cursor + record_size(len) as u64 <= head;
            if fits && plausible {
                inner.copy_out(self.cursor + RECORD_HEADER as u64, &mut out[..len]);
            }
            // Were the bytes overwritten while they were copied?
            fence(Ordering::Acquire);
            if c.reserve.load(Ordering::Relaxed).wrapping_sub(self.cursor) > capacity || !plausible
            {
                let committed = c.head.load(Ordering::Acquire);
                self.skip_overrun(committed);
                continue;
            }
            if !fits {
                return Err(ReadError::TooSmall { needed: len });
            }
            self.lost_records += seq.saturating_sub(self.next_seq);
            self.pending_loss = 0;
            self.next_seq = seq + 1;
            self.cursor += record_size(len) as u64;
            return Ok(Some(Record {
                tag,
                len,
                time_ns,
                seq,
            }));
        }
    }

    /// Waits up to `timeout` for a record to read (sleeping 1 ms at a time).
    /// For a reader's own thread, never the audio thread.
    pub fn wait(&self, timeout: Duration) -> bool {
        let c = self.inner.control();
        let start = Instant::now();
        loop {
            c.reader_beat_ns.store(now_ns(), Ordering::Relaxed);
            if c.head.load(Ordering::Acquire) != self.cursor {
                return true;
            }
            if start.elapsed() >= timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn skip_overrun(&mut self, head: u64) {
        if head == self.cursor {
            return;
        }
        self.lost_bytes += head.saturating_sub(self.cursor);
        self.cursor = head;
        let c = self.inner.control();
        let next = c.records.load(Ordering::Acquire);
        self.pending_loss = if c.reserve.load(Ordering::Acquire) == head {
            next.saturating_sub(self.next_seq).max(1)
        } else {
            1
        };
    }

    /// Records skipped, including overruns before the first or after the last read.
    /// While publication is in flight, count at least one until the next sequence arrives.
    pub fn lost_records(&self) -> u64 {
        self.lost_records + self.pending_loss
    }

    /// Ring bytes skipped because the writer got a full ring ahead.
    pub fn lost_bytes(&self) -> u64 {
        self.lost_bytes
    }

    /// Bytes written that this reader has not read yet.
    pub fn pending(&self) -> usize {
        self.inner
            .control()
            .head
            .load(Ordering::Acquire)
            .saturating_sub(self.cursor) as usize
    }
}

/// Plain values whose bytes can be sent as they are.
pub trait Plain: Copy + sealed::Sealed {}

mod sealed {
    pub trait Sealed {}
}

macro_rules! plain {
    ($($t:ty),*) => { $( impl sealed::Sealed for $t {} impl Plain for $t {} )* };
}
plain!(u8, i8, u16, i16, u32, i32, u64, i64, f32, f64);

/// The bytes of `values` (for example a channel of samples), without copying.
pub fn as_bytes<T: Plain>(values: &[T]) -> &[u8] {
    // SAFETY: `Plain` types have no padding and every bit pattern is valid.
    unsafe {
        std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values))
    }
}

/// The bytes of `values`, to read a record into (for example samples).
pub fn as_bytes_mut<T: Plain>(values: &mut [T]) -> &mut [u8] {
    // SAFETY: as in `as_bytes`; any bytes written are a valid `T`.
    unsafe {
        std::slice::from_raw_parts_mut(
            values.as_mut_ptr() as *mut u8,
            std::mem::size_of_val(values),
        )
    }
}

/// The clock of the records' time stamps, in nanoseconds: monotonic and the
/// same in every process of the machine (Windows: `QueryPerformanceCounter`;
/// Unix: `CLOCK_MONOTONIC`).
pub fn now_ns() -> u64 {
    crate::shmem::clock_ns()
}

fn age(time_ns: u64) -> Duration {
    if time_ns == 0 {
        Duration::MAX
    } else {
        Duration::from_nanos(now_ns().saturating_sub(time_ns))
    }
}

fn record_size(len: usize) -> usize {
    (RECORD_HEADER + len).next_multiple_of(ALIGN)
}

fn max_record(capacity: usize) -> usize {
    capacity / 2 - RECORD_HEADER
}

fn new_token() -> u64 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    ((std::process::id() as u64) << 32) | NEXT.fetch_add(1, Ordering::Relaxed) as u64
}

/// Whether process `pid` runs. When it cannot be told, it counts as running.
pub(crate) fn process_alive(pid: u32) -> bool {
    if pid == std::process::id() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
            fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
            fn CloseHandle(handle: *mut c_void) -> i32;
            fn GetLastError() -> u32;
        }
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        const STILL_ACTIVE: u32 = 259;
        const ERROR_INVALID_PARAMETER: u32 = 87;
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            // No such process; anything else (access denied) means it exists.
            return unsafe { GetLastError() } != ERROR_INVALID_PARAMETER;
        }
        let mut code = 0u32;
        let ok = unsafe { GetExitCodeProcess(handle, &mut code) };
        unsafe { CloseHandle(handle) };
        ok == 0 || code == STILL_ACTIVE
    }
    #[cfg(unix)]
    {
        let sent = unsafe { libc::kill(pid as libc::pid_t, 0) } == 0;
        sent || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique(name: &str) -> String {
        format!("ferritron-test/{}/megalink/{name}", std::process::id())
    }

    /// A record whose every byte follows from its sequence number, so a torn
    /// record shows.
    fn pattern(seq: u64, len: usize) -> Vec<u8> {
        (0..len)
            .map(|i| (seq as usize * 31 + i * 7) as u8)
            .collect()
    }

    #[test]
    fn records_arrive_in_order_with_their_tag_time_and_parts() {
        let ns = unique("order");
        let link = MegaLink::open(&ns, "c", 4096).unwrap();
        let writer = link.writer().unwrap();
        let mut reader = MegaLink::join(&ns, "c").unwrap().reader();
        let mut buf = vec![0u8; reader.max_record()];
        assert_eq!(reader.read(&mut buf), Ok(None), "nothing written yet");
        let left = [0.5f32, -0.25, 1.0];
        let right = [0.0f32, 0.75, -1.0];
        let before = now_ns();
        assert!(writer.write(7, &[as_bytes(&left), as_bytes(&right)]));
        assert!(writer.write_at(8, 123, &[b"hello"]));
        let r = reader.read(&mut buf).unwrap().unwrap();
        assert_eq!((r.tag, r.len, r.seq), (7, 24, 0));
        assert!(r.time_ns >= before && r.time_ns <= now_ns());
        let mut samples = [0f32; 6];
        as_bytes_mut(&mut samples).copy_from_slice(&buf[..24]);
        assert_eq!(samples, [0.5, -0.25, 1.0, 0.0, 0.75, -1.0]);
        let r = reader.read(&mut buf).unwrap().unwrap();
        assert_eq!(
            (r.tag, r.time_ns, r.seq, &buf[..r.len]),
            (8, 123, 1, &b"hello"[..])
        );
        assert_eq!(reader.read(&mut buf), Ok(None));
        assert_eq!((reader.lost_records(), reader.lost_bytes()), (0, 0));
    }

    #[test]
    fn the_ring_wraps_many_times_without_losing_a_record_read_in_time() {
        let link = MegaLink::open(&unique("wrap"), "c", 4096).unwrap();
        let writer = link.writer().unwrap();
        let mut reader = link.reader();
        let mut buf = vec![0u8; reader.max_record()];
        for seq in 0..5_000u64 {
            let len = (seq as usize * 13) % 900;
            assert!(writer.write(1, &[&pattern(seq, len)]));
            let r = reader.read(&mut buf).unwrap().unwrap();
            assert_eq!((r.seq, r.len), (seq, len));
            assert_eq!(&buf[..len], &pattern(seq, len)[..]);
        }
        assert_eq!(reader.lost_records(), 0);
    }

    #[test]
    fn a_reader_left_behind_skips_ahead_and_counts_what_it_lost() {
        let link = MegaLink::open(&unique("overrun"), "c", 4096).unwrap();
        let writer = link.writer().unwrap();
        let mut reader = link.reader();
        let mut buf = vec![0u8; reader.max_record()];
        assert!(writer.write(0, &[&pattern(0, 100)]));
        assert_eq!(reader.read(&mut buf).unwrap().unwrap().seq, 0);
        // Far more than the ring holds, unread.
        for seq in 1..200u64 {
            assert!(writer.write(0, &[&pattern(seq, 100)]));
        }
        assert_eq!(
            reader.read(&mut buf),
            Ok(None),
            "skipped to the newest data"
        );
        assert!(reader.lost_bytes() > 4096);
        assert_eq!(reader.lost_records(), 199);
        assert!(writer.write(0, &[&pattern(200, 100)]));
        let r = reader.read(&mut buf).unwrap().unwrap();
        assert_eq!(r.seq, 200);
        assert_eq!(&buf[..100], &pattern(200, 100)[..]);
        assert_eq!(reader.lost_records(), 199);
    }

    #[test]
    fn a_reader_never_sees_a_torn_record() {
        let link = MegaLink::open(&unique("torn"), "c", 8192).unwrap();
        let writer = link.writer().unwrap();
        let mut reader = link.reader();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let thread = {
            let done = done.clone();
            std::thread::spawn(move || {
                for seq in 0..200_000u64 {
                    let len = 64 + (seq as usize * 37) % 1500;
                    writer.write(seq as u32, &[&pattern(seq, len)]);
                }
                done.store(true, Ordering::Release);
            })
        };
        let mut buf = vec![0u8; reader.max_record()];
        let mut read = 0u64;
        while !done.load(Ordering::Acquire) || reader.pending() > 0 {
            if let Ok(Some(r)) = reader.read(&mut buf) {
                assert_eq!(r.tag as u64, r.seq);
                assert_eq!(
                    &buf[..r.len],
                    &pattern(r.seq, r.len)[..],
                    "record {} was torn",
                    r.seq
                );
                read += 1;
            }
        }
        thread.join().unwrap();
        assert!(read > 0);
        assert!(read + reader.lost_records() <= 200_000);
    }

    #[test]
    fn a_small_buffer_keeps_the_record_next() {
        let link = MegaLink::open(&unique("small"), "c", 4096).unwrap();
        let writer = link.writer().unwrap();
        let mut reader = link.reader();
        assert!(writer.write(3, &[&[9u8; 40]]));
        let mut small = [0u8; 8];
        assert_eq!(
            reader.read(&mut small),
            Err(ReadError::TooSmall { needed: 40 })
        );
        let mut big = [0u8; 64];
        let r = reader.read(&mut big).unwrap().unwrap();
        assert_eq!((r.tag, r.len, big[39]), (3, 40, 9));
    }

    #[test]
    fn records_larger_than_half_the_ring_are_refused() {
        let link = MegaLink::open(&unique("large"), "c", 4096).unwrap();
        let writer = link.writer().unwrap();
        assert_eq!(writer.max_record(), 2048 - RECORD_HEADER);
        assert!(!writer.write(0, &[&vec![0u8; writer.max_record() + 1]]));
        assert!(writer.write(0, &[&vec![0u8; writer.max_record()]]));
    }

    #[test]
    fn one_writer_at_a_time_and_a_dead_one_is_replaced() {
        let link = MegaLink::open(&unique("writer"), "c", 4096).unwrap();
        let first = link.writer().unwrap();
        assert!(link.writer().is_none(), "the first writer still holds it");
        drop(first);
        let second = link.writer().unwrap();
        assert!(second.is_current());
        // A writer whose process is gone (pid 0x7fff_fff1 does not run).
        let c = link.inner.control();
        c.writer
            .store((0x7fff_fff1u64 << 32) | 1, Ordering::Release);
        c.reserve
            .store(c.head.load(Ordering::Acquire) + 64, Ordering::Release); // died mid-record
        assert!(!second.is_current());
        assert!(!second.write(0, &[b"x"]), "a replaced writer cannot write");
        let third = link.writer().expect("a dead writer is replaced");
        let mut reader = link.reader();
        assert!(third.write(0, &[b"after"]));
        let mut buf = [0u8; 16];
        let len = reader.read(&mut buf).unwrap().unwrap().len;
        assert_eq!(&buf[..len], b"after");
        drop(second); // must not release the third writer's hold
        assert!(third.is_current());
    }

    #[test]
    fn the_first_user_sets_the_capacity() {
        let ns = unique("capacity");
        assert_eq!(
            MegaLink::join(&ns, "c").err().map(|e| e.kind()),
            Some(std::io::ErrorKind::NotFound)
        );
        let a = MegaLink::open(&ns, "c", 100_000).unwrap();
        assert_eq!(a.capacity(), 131_072);
        let b = MegaLink::open(&ns, "c", 4096).unwrap();
        assert_eq!(b.capacity(), 131_072, "the channel keeps its size");
        assert_eq!(MegaLink::join(&ns, "c").unwrap().capacity(), 131_072);
        assert_eq!(
            MegaLink::open(&unique("min"), "c", 1).unwrap().capacity(),
            MIN_CAPACITY
        );
        assert!(MegaLink::open(&unique("max"), "c", MAX_CAPACITY + 1).is_err());
    }

    #[test]
    fn writer_and_readers_see_each_other() {
        let link = MegaLink::open(&unique("presence"), "c", 4096).unwrap();
        assert!(!link.has_writer(Duration::from_secs(1)));
        let writer = link.writer().unwrap();
        assert!(link.has_writer(Duration::from_secs(1)));
        assert!(!writer.has_reader(Duration::from_secs(1)), "no reader yet");
        let reader = link.reader();
        assert!(writer.has_reader(Duration::from_secs(1)));
        assert!(!reader.wait(Duration::from_millis(5)));
        writer.write(0, &[]);
        assert!(reader.wait(Duration::from_millis(5)));
        drop(writer);
        assert!(!link.has_writer(Duration::from_secs(1)));
    }

    /// Child side of `records_cross_process_boundaries` (does nothing unless
    /// started by it).
    #[test]
    fn child_writer() {
        let Some(namespace) = crate::util::dev_env_str("FERRITRON_MEGALINK_CHILD") else {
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
        let namespace = unique("process");
        // Joined first, so the channel exists while the child runs.
        let mut reader = MegaLink::open(&namespace, "x", 1 << 16).unwrap().reader();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "megalink::tests::child_writer", "--quiet"])
            .env("FERRITRON_MEGALINK_CHILD", &namespace)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut buf = vec![0u8; reader.max_record()];
        let start = Instant::now();
        let mut seen = 0;
        while start.elapsed() < Duration::from_secs(10) && seen < 50 {
            if reader.wait(Duration::from_millis(50))
                && let Ok(Some(r)) = reader.read(&mut buf)
            {
                assert_eq!(r.tag, 42);
                assert_eq!(&buf[..r.len], &pattern(r.seq, 1000)[..]);
                seen += 1;
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(seen, 50, "records from the other process did not arrive");
    }
}
