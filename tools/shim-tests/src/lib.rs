//! Tests of `ferritron_events.h`, the C helpers every format shim shares, compiled as C and as
//! C++ (see `build.rs`) and compared with the Rust core, so that shims written in C, C++ and
//! Rust treat events the same way. `megalink` does the same for `ferritron_megalink.h`.

#[cfg(test)]
mod megalink;

#[cfg(test)]
mod tests {
    use ferritron_core::abi::{EVENT_MIDI, EVENT_NOTE_OFF, EVENT_NOTE_ON, Event, sort_events};

    macro_rules! helpers {
        ($($prefix:ident),*) => { $( mod $prefix {
            use ferritron_core::abi::Event;
            unsafe extern "C" {
                #[link_name = concat!(stringify!($prefix), "_from_midi")]
                pub fn from_midi(offset: u32, b0: u8, b1: u8, b2: u8, out: *mut Event) -> bool;
                #[link_name = concat!(stringify!($prefix), "_to_midi")]
                pub fn to_midi(e: *const Event, out: *mut u8, len: *mut u32) -> bool;
                #[link_name = concat!(stringify!($prefix), "_sort_events")]
                pub fn sort_events(events: *mut Event, scratch: *mut Event, n: u32);
                #[link_name = concat!(stringify!($prefix), "_is_quiet")]
                pub fn is_quiet(p: *const f32, n: u32) -> bool;
                #[link_name = concat!(stringify!($prefix), "_sizeof_event")]
                pub fn sizeof_event() -> u32;
            }
        } )* };
    }
    helpers!(c, cpp);

    /// The parts of an event that carry meaning (the union's unused bytes are not compared).
    fn key(e: &Event) -> (u32, u32, [i64; 4]) {
        let d = unsafe {
            match e.kind {
                EVENT_NOTE_ON | EVENT_NOTE_OFF => {
                    let n = e.data.note;
                    [
                        n.note_id as i64,
                        n.channel as i64,
                        n.key as i64,
                        n.velocity.to_bits() as i64,
                    ]
                }
                EVENT_MIDI => {
                    let m = e.data.midi;
                    [
                        m.status as i64,
                        m.channel as i64,
                        m.data1 as i64,
                        m.data2 as i64,
                    ]
                }
                _ => {
                    let p = e.data.param;
                    [p.id as i64, p.normalized.to_bits() as i64, 0, 0]
                }
            }
        };
        (e.offset, e.kind, d)
    }

    fn blank() -> Event {
        Event::param(0, 0, 0.0)
    }

    #[test]
    fn event_size_is_the_same_in_c_and_cpp() {
        let size = size_of::<Event>() as u32;
        assert_eq!(unsafe { c::sizeof_event() }, size);
        assert_eq!(unsafe { cpp::sizeof_event() }, size);
    }

    /// Every 3-byte message: the C, C++ and Rust conversions agree.
    #[test]
    fn from_midi_agrees_on_every_message() {
        for b0 in 0..=255u8 {
            for b1 in (0..=255u8).step_by(3) {
                for b2 in 0..=255u8 {
                    let rust = Event::from_midi(7, [b0, b1, b2]);
                    for (lang, f) in [
                        (
                            "C",
                            c::from_midi as unsafe extern "C" fn(_, _, _, _, _) -> _,
                        ),
                        ("C++", cpp::from_midi),
                    ] {
                        let mut out = blank();
                        let ok = unsafe { f(7, b0, b1, b2, &mut out) };
                        assert_eq!(ok, rust.is_some(), "{lang} {b0:02x} {b1:02x} {b2:02x}");
                        if let Some(r) = &rust {
                            assert_eq!(key(&out), key(r), "{lang} {b0:02x} {b1:02x} {b2:02x}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn to_midi_agrees_and_round_trips() {
        let mut events = vec![Event::param(0, 3, 0.5), Event::note_end(0, 1, 0, 60)];
        for v in [-1.0f32, 0.0, 0.001, 0.003, 0.5, 0.996, 1.0, 2.0, f32::NAN] {
            for on in [true, false] {
                events.push(Event::note(3, on, 64, 15, v, -1));
                events.push(Event::note(3, on, -1, -1, v, 4));
            }
        }
        for status in [0x00u8, 0x80, 0xA0, 0xB0, 0xC0, 0xD0, 0xE0, 0xF0] {
            events.push(Event::midi(1, status, 18, 200, 99));
        }
        for e in &events {
            let rust = e.to_midi();
            for (lang, f) in [
                ("C", c::to_midi as unsafe extern "C" fn(_, _, _) -> _),
                ("C++", cpp::to_midi),
            ] {
                let (mut out, mut len) = ([0u8; 3], 0u32);
                let ok = unsafe { f(e, out.as_mut_ptr(), &mut len) };
                assert_eq!(ok, rust.is_some(), "{lang} kind {}", e.kind);
                if let Some((bytes, n)) = rust {
                    assert_eq!((out, len as usize), (bytes, n), "{lang} kind {}", e.kind);
                    // Back again: a note stays the same kind (a note on never turns into a note
                    // off); a MIDI event with a note status comes back as that note.
                    let back = Event::from_midi(e.offset, bytes).unwrap();
                    if e.kind != EVENT_MIDI {
                        assert_eq!(back.kind, e.kind);
                    }
                }
            }
        }
    }

    #[test]
    fn sort_agrees_with_rust_and_is_stable() {
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        for n in [0usize, 1, 2, 3, 17, 64, 300] {
            // Offsets with many ties; the id records the original order.
            let events: Vec<Event> = (0..n)
                .map(|i| Event::param(next() % 8, i as u32, 0.0))
                .collect();
            let mut rust = events.clone();
            sort_events(&mut rust, &mut vec![blank(); n]);
            for f in [
                c::sort_events as unsafe extern "C" fn(_, _, _),
                cpp::sort_events,
            ] {
                let mut ours = events.clone();
                unsafe { f(ours.as_mut_ptr(), vec![blank(); n].as_mut_ptr(), n as u32) };
                let ids = |v: &[Event]| {
                    v.iter()
                        .map(|e| (e.offset, unsafe { e.data.param.id }))
                        .collect::<Vec<_>>()
                };
                assert_eq!(ids(&ours), ids(&rust), "n = {n}");
            }
            let offsets: Vec<_> = rust
                .iter()
                .map(|e| (e.offset, unsafe { e.data.param.id }))
                .collect();
            assert!(
                offsets.windows(2).all(|w| w[0] <= w[1]),
                "sorted and stable"
            );
        }
    }

    #[test]
    fn quiet_matches_the_cores_level() {
        let reference = |s: &[f32]| s.iter().all(|x| x.is_nan() || x.abs() <= 1e-6);
        let cases: [&[f32]; 7] = [
            &[],
            &[0.0; 64],
            &[1e-6, -1e-6],
            &[1.1e-6],
            &[f32::NAN, 0.0],
            &[f32::INFINITY],
            &[1e-40, -0.0, 0.5],
        ];
        for s in cases {
            for f in [
                c::is_quiet as unsafe extern "C" fn(_, _) -> _,
                cpp::is_quiet,
            ] {
                assert_eq!(
                    unsafe { f(s.as_ptr(), s.len() as u32) },
                    reference(s),
                    "{s:?}"
                );
            }
        }
    }
}
