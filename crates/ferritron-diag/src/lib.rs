//! Diagnostic reports for Ferritron plugins (`ferritron::diag`, feature `diag`).
//!
//! A report is a PDF that a user saves from the plugin's editor and sends with a bug report or a
//! test result: the computer, the host, what draws the editor, how each instance of the plugin has
//! been processing, and a short self-test the plugin runs offline. The same data rides inside the
//! PDF as a JSON attachment, for tools.
//!
//! The pieces, used together or alone:
//!
//! - [`Report`], [`Section`], [`Mark`]: the report itself, its findings (the summary box at the
//!   top) and its sections of rows. [`Report::to_pdf`] / [`Report::write_pdf`] write it.
//! - [`system::collect`]: OS, CPU, SIMD, memory, the host application and the plugin format this
//!   copy was loaded as. [`Report::add_system`] turns it into the "Computer" and "Host" sections.
//! - [`Graphics`]: what draws the editors ([`Graphics::current`] with the `gpu-view` feature);
//!   [`Report::add_graphics`].
//! - [`RunStats`]: atomics the audio thread updates per block (a few relaxed stores) and the
//!   editor reads: rate, block sizes, the time each block took against its budget, late blocks.
//!   Attach it to the instance (`InstanceHandle::attach`) to read it from the editor;
//!   [`Report::add_run`] writes its section.
//! - [`SelfTest`]: the results of the plugin's own offline checks, with helpers for a test
//!   signal; [`Report::add_self_test`].
//! - [`reveal`]: shows a saved file in Explorer / Finder.
//!
//! Privacy: nothing here reads a user or computer name or folder paths (the host and the plugin
//! are named by their file names only). What a plugin adds is up to the plugin.
//!
//! The PDF uses the standard Helvetica fonts (nothing embedded), so its text is Latin: other
//! characters print as "?". Write the report in English; the editor around it can be localized.

pub mod pdf;
pub mod run;
pub mod selftest;
pub mod system;
mod time;

pub use run::{RunFacts, RunStats};
pub use selftest::{Check, SelfTest};
pub use system::System;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How a row or a finding reads. Ordered: the worst finding decides the report's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mark {
    /// A plain fact (no label).
    Info,
    /// Checked and fine ("OK").
    Ok,
    /// Worth a look ("CHECK").
    Warn,
    /// Something is wrong ("FAIL").
    Fail,
}

impl Mark {
    /// The word used in the JSON data: "info", "ok", "check", "fail".
    pub fn word(self) -> &'static str {
        match self {
            Mark::Info => "info",
            Mark::Ok => "ok",
            Mark::Warn => "check",
            Mark::Fail => "fail",
        }
    }
}

/// One line of a section: a name, a value, and how it reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    pub value: String,
    pub mark: Mark,
}

/// A titled group of rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

impl Section {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            rows: Vec::new(),
        }
    }

    /// Adds a plain row.
    pub fn row(&mut self, key: impl Into<String>, value: impl Into<String>) -> &mut Self {
        self.mark(key, value, Mark::Info)
    }

    /// Adds a row with a mark (OK / CHECK / FAIL at its right).
    pub fn mark(
        &mut self,
        key: impl Into<String>,
        value: impl Into<String>,
        mark: Mark,
    ) -> &mut Self {
        self.rows.push(Row {
            key: key.into(),
            value: value.into(),
            mark,
        });
        self
    }
}

/// What draws the editors, for the "Graphics" section.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graphics {
    /// The GPU adapter ("NVIDIA GeForce RTX 3060"); empty when no device was made yet.
    pub adapter: String,
    /// The graphics API ("Dx12", "Metal", "Vulkan").
    pub backend: String,
    /// "DiscreteGpu", "IntegratedGpu", "VirtualGpu", "Cpu", "Other".
    pub device_type: String,
    pub driver: String,
    /// An editor drew on the CPU because no GPU could present to its window.
    pub cpu_fallback: bool,
    /// The CPU mode was asked for (`FERRITRON_GPU_VIEW=cpu`).
    pub cpu_forced: bool,
    /// The display's refresh rate, where the system says.
    pub refresh_hz: Option<f64>,
}

impl Graphics {
    /// What has drawn this process's editors so far; `None` before the first editor opened.
    #[cfg(feature = "gpu-view")]
    pub fn current() -> Option<Self> {
        let r = ferritron_gpu_view::renderer_info()?;
        Some(Self {
            adapter: r.adapter,
            backend: r.backend,
            device_type: r.device_type,
            driver: r.driver,
            cpu_fallback: r.cpu_fallback,
            cpu_forced: r.cpu_forced,
            refresh_hz: ferritron_gpu_view::display_refresh_hz(),
        })
    }
}

/// A diagnostic report: findings and sections, written as a PDF with its data attached as JSON.
#[derive(Clone, Debug)]
pub struct Report {
    /// The title at the top ("Athena-LX Diagnostic Report").
    pub title: String,
    /// The product's name ("Athena-LX") and version as shown ("1.0.0-dev (7f7e8ee)").
    pub product: String,
    pub version: String,
    /// A short random ID ("3F2A-91C0"), for matching a report with a message.
    pub id: String,
    pub created: SystemTime,
    /// The summary at the top, in order.
    pub findings: Vec<(Mark, String)>,
    pub sections: Vec<Section>,
    /// The JSON data's schema name ("athena-lx-diagnostics/1").
    pub schema: String,
    /// The band across the top of the first page (RGB, 0..1).
    pub accent: [f64; 3],
}

impl Report {
    /// A report made now, titled "<product> Diagnostic Report".
    pub fn new(product: &str, version: &str) -> Self {
        Self::at(product, version, SystemTime::now())
    }

    /// A report as if made at `created` (tests).
    pub fn at(product: &str, version: &str, created: SystemTime) -> Self {
        let slug: String = product
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        Self {
            title: format!("{product} Diagnostic Report"),
            product: product.to_string(),
            version: version.to_string(),
            id: time::report_id(created),
            created,
            findings: Vec::new(),
            sections: Vec::new(),
            schema: format!("{}-diagnostics/1", slug.trim_matches('-')),
            accent: [0.96, 0.77, 0.09],
        }
    }

    /// "Athena-LX 1.0.0".
    pub fn product_line(&self) -> String {
        if self.version.is_empty() {
            self.product.clone()
        } else {
            format!("{} {}", self.product, self.version)
        }
    }

    /// The line under the title: the product, when, the report ID.
    pub fn subtitle(&self) -> String {
        format!(
            "{}  |  Created {}  |  Report ID {}",
            self.product_line(),
            time::readable(self.created),
            self.id
        )
    }

    /// Adds a line to the summary at the top.
    pub fn finding(&mut self, mark: Mark, text: impl Into<String>) -> &mut Self {
        self.findings.push((mark, text.into()));
        self
    }

    /// Adds a section at the end.
    pub fn push(&mut self, section: Section) -> &mut Self {
        self.sections.push(section);
        self
    }

    /// The result: the worst finding (none, or only notes: OK).
    pub fn overall(&self) -> Mark {
        self.findings
            .iter()
            .map(|(m, _)| *m)
            .max()
            .filter(|m| *m > Mark::Ok)
            .unwrap_or(Mark::Ok)
    }

    /// Puts `text` first in the summary when nothing needs a look (call it last).
    pub fn note_if_clean(&mut self, text: impl Into<String>) -> &mut Self {
        if self.findings.iter().all(|(m, _)| *m <= Mark::Ok) {
            self.findings.insert(0, (Mark::Ok, text.into()));
        }
        self
    }

    /// The file name to offer: "Athena-LX-diagnostics-20261125-0912.pdf" (UTC).
    pub fn file_name(&self) -> String {
        suggested_file_name(&self.product, self.created)
    }

    /// The section "Report": the product, the plugin format, the time and the ID. `build` says
    /// what kind of build this is ("development build", "release build").
    pub fn add_header(&mut self, sys: &System, build: &str) -> &mut Self {
        let mut s = Section::new("Report");
        s.row(
            "Product",
            format!("{} ({}, {build})", self.product_line(), sys.format),
        );
        s.row("Created", time::readable(self.created));
        s.row("Report ID", self.id.clone());
        self.push(s)
    }

    /// The sections "Computer" and "Host"; a finding when memory is short (under 4 GB).
    pub fn add_system(&mut self, sys: &System) -> &mut Self {
        let mut pc = Section::new("Computer");
        pc.row("Operating system", sys.os.clone());
        pc.row("CPU", sys.cpu.clone());
        pc.row("Logical processors", sys.threads.to_string());
        pc.row("SIMD", sys.simd.clone());
        match sys.memory {
            Some(m) if m < 4 << 30 => {
                pc.mark("Memory", gib(m), Mark::Warn);
                self.finding(
                    Mark::Warn,
                    format!("Only {} of memory is installed.", gib(m)),
                );
            }
            Some(m) => {
                pc.row("Memory", gib(m));
            }
            None => {
                pc.row("Memory", "unknown");
            }
        }
        pc.row("Architecture", sys.arch);
        self.push(pc);

        let mut host = Section::new("Host");
        host.row("Host application", sys.host_line());
        host.row("Executable", sys.host_file.clone());
        if sys.format == "Unknown" {
            host.mark(
                "Plugin format",
                "unknown (not loaded from a plugin bundle)",
                Mark::Warn,
            );
        } else {
            host.row("Plugin format", sys.format.clone());
        }
        self.push(host)
    }

    /// The section "Graphics": what draws the editor, plus the plugin's own `rows` (window size,
    /// theme, language...). A finding when the editor fell back to drawing on the CPU.
    pub fn add_graphics(&mut self, g: Option<&Graphics>, rows: &[(&str, String)]) -> &mut Self {
        let mut s = Section::new("Graphics");
        match g {
            Some(g) => {
                if g.cpu_fallback {
                    s.mark(
                        "Renderer",
                        "CPU (no usable GPU for the editor window)",
                        Mark::Warn,
                    );
                    self.finding(Mark::Warn, "The editor draws on the CPU because no GPU could present to its window (slower drawing).");
                } else if g.cpu_forced {
                    s.row("Renderer", "CPU (asked for with FERRITRON_GPU_VIEW=cpu)");
                } else {
                    s.mark("Renderer", "GPU", Mark::Ok);
                }
                if !g.adapter.is_empty() {
                    s.row("GPU", g.adapter.clone());
                    s.row("Graphics API", g.backend.clone());
                    s.row("GPU type", g.device_type.clone());
                    if !g.driver.is_empty() {
                        s.row("Driver", g.driver.clone());
                    }
                }
                if let Some(hz) = g.refresh_hz {
                    s.row("Display refresh", format!("{hz:.0} Hz"));
                }
            }
            None => {
                s.row("Renderer", "no editor has opened a window yet");
            }
        }
        for (k, v) in rows {
            s.row(*k, v.clone());
        }
        self.push(s)
    }

    /// A section titled `title` for one instance: the plugin's own `rows` first (its settings),
    /// then how it has been processing (from [`RunStats::snapshot`]). Findings for late blocks and a
    /// high load name the section by `label` ("Instance 2").
    pub fn add_run(
        &mut self,
        title: &str,
        label: &str,
        run: &RunFacts,
        rows: &[(&str, String)],
    ) -> &mut Self {
        let mut s = Section::new(title);
        if run.activations == 0 {
            s.row("State", "not activated by the host yet");
        } else {
            s.row(
                "Audio",
                format!(
                    "{:.0} Hz, blocks up to {} samples (last {}){}",
                    run.sample_rate,
                    run.max_block,
                    run.last_frames,
                    if run.offline { ", offline render" } else { "" }
                ),
            );
            if run.sample_rate < 44_100.0 || run.sample_rate > 192_000.0 {
                self.finding(
                    Mark::Info,
                    format!(
                        "{label} runs at an unusual sample rate ({:.0} Hz).",
                        run.sample_rate
                    ),
                );
            }
        }
        for (k, v) in rows {
            s.row(*k, v.clone());
        }
        if run.blocks > 0 {
            s.row(
                "Audio processed",
                format!(
                    "{} ({} blocks, {} activation{})",
                    duration(run.audio_seconds()),
                    run.blocks,
                    run.activations,
                    if run.activations == 1 { "" } else { "s" }
                ),
            );
            let avg = run.avg_load() * 100.0;
            let peak = f64::from(run.peak_ppm) / 1e4;
            let busy = avg > 50.0;
            s.mark(
                "DSP load (one core)",
                format!("average {avg:.1}%, highest block {peak:.0}%"),
                if busy { Mark::Warn } else { Mark::Ok },
            );
            if busy {
                self.finding(
                    Mark::Warn,
                    format!("{label} uses {avg:.0}% of one core on average."),
                );
            }
            if run.overruns > 0 {
                s.mark(
                    "Late blocks",
                    format!("{} block(s) took longer than real time", run.overruns),
                    Mark::Warn,
                );
                self.finding(
                    Mark::Warn,
                    format!(
                        "{label}: {} block(s) took longer than real time (possible dropouts).",
                        run.overruns
                    ),
                );
            } else {
                s.mark("Late blocks", "none", Mark::Ok);
            }
            if run.non_finite > 0 {
                s.mark(
                    "Output",
                    format!("{} block(s) had non-finite samples", run.non_finite),
                    Mark::Fail,
                );
                self.finding(Mark::Fail, format!("{label}: the output had non-finite samples (NaN or infinity) in {} block(s).", run.non_finite));
            } else if run.checks_output {
                s.mark("Output", "always finite", Mark::Ok);
            }
        } else {
            s.row("Audio processed", "none yet");
        }
        self.push(s)
    }

    /// The self-test's section; a failed check becomes a finding. A speed under `min_speed_x`
    /// times real time is a finding too.
    pub fn add_self_test(&mut self, t: &SelfTest, min_speed_x: f64) -> &mut Self {
        let mut s = Section::new("Self-test (offline, on a copy)");
        for c in &t.checks {
            s.mark(
                c.name.clone(),
                c.detail.clone(),
                if c.ok { Mark::Ok } else { Mark::Fail },
            );
            if !c.ok {
                self.finding(
                    Mark::Fail,
                    format!("Self-test failed: {} - {}", c.name, c.detail),
                );
            }
        }
        if let Some((label, x)) = &t.speed {
            let slow = *x > 0.0 && *x < min_speed_x;
            let one_core = if *x > 0.0 { 100.0 / x } else { 0.0 };
            s.mark(
                label.clone(),
                format!("{x:.0}x real time (about {one_core:.1}% of one core)"),
                if slow { Mark::Warn } else { Mark::Info },
            );
            if slow {
                self.finding(Mark::Warn, format!("This computer runs the plugin at only {x:.0}x real time: little headroom for many instances."));
            }
        }
        self.push(s)
    }

    /// The section "Log": the last `max` lines of the plugin's in-memory log (`ferritron::log`:
    /// what Ferritron reported while the plugin ran, such as the editor drawing on the CPU or a
    /// panic caught in the plugin's code), oldest first, with when the log started. A finding when
    /// it holds a caught panic.
    pub fn add_log(&mut self, max: usize) -> &mut Self {
        let lines = ferritron_core::log::lines();
        let (started, dropped) = ferritron_core::log::started_and_dropped();
        let mut s = Section::new("Log");
        if lines.is_empty() {
            s.row("Messages", "none since the plugin was loaded");
            return self.push(s);
        }
        let started = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(started);
        s.row("Started", time::readable(started));
        let skipped = lines.len().saturating_sub(max) as u64 + dropped;
        if skipped > 0 {
            s.row("Earlier messages", format!("{skipped} not shown"));
        }
        let panics = lines.iter().filter(|l| l.source == "panic").count();
        for l in lines.iter().skip(lines.len().saturating_sub(max)) {
            let mark = if l.source == "panic" {
                Mark::Warn
            } else {
                Mark::Info
            };
            s.mark(
                format!("+{:.3} s", l.at),
                format!("[{}] {}", l.source, l.message),
                mark,
            );
        }
        if panics > 0 {
            self.finding(
                Mark::Warn,
                format!("The log holds {panics} panic(s) caught in the plugin's code (see Log)."),
            );
        }
        self.push(s)
    }

    /// The report as plain text (to copy and paste into a message): the title, the summary, then
    /// every section as `key: value` lines.
    pub fn to_text(&self) -> String {
        let label = |m: Mark| match m {
            Mark::Info => "",
            Mark::Ok => "[OK] ",
            Mark::Warn => "[CHECK] ",
            Mark::Fail => "[FAIL] ",
        };
        let result = match self.overall() {
            Mark::Fail => "FAIL",
            Mark::Warn => "CHECK",
            _ => "OK",
        };
        let mut o = format!("{}\n{}\n\nResult: {result}\n", self.title, self.subtitle());
        for (m, t) in &self.findings {
            o.push_str(&format!("- {}{t}\n", label(*m)));
        }
        for s in &self.sections {
            o.push_str(&format!("\n== {} ==\n", s.title));
            for r in &s.rows {
                o.push_str(&format!("{}{}: {}\n", label(r.mark), r.key, r.value));
            }
        }
        o
    }

    /// The report's data as JSON (attached to the PDF).
    pub fn to_json(&self) -> Vec<u8> {
        let q = json_string;
        let mut o = String::new();
        o.push_str("{\n");
        o.push_str(&format!("  \"schema\": {},\n", q(&self.schema)));
        o.push_str(&format!("  \"title\": {},\n", q(&self.title)));
        o.push_str(&format!("  \"product\": {},\n", q(&self.product)));
        o.push_str(&format!("  \"version\": {},\n", q(&self.version)));
        o.push_str(&format!("  \"id\": {},\n", q(&self.id)));
        o.push_str(&format!(
            "  \"created\": {},\n",
            q(&time::iso(self.created))
        ));
        o.push_str(&format!("  \"result\": {},\n", q(self.overall().word())));
        o.push_str("  \"findings\": [");
        for (i, (m, t)) in self.findings.iter().enumerate() {
            o.push_str(if i == 0 { "\n" } else { ",\n" });
            o.push_str(&format!(
                "    {{\"mark\": {}, \"text\": {}}}",
                q(m.word()),
                q(t)
            ));
        }
        o.push_str(if self.findings.is_empty() {
            "],\n"
        } else {
            "\n  ],\n"
        });
        o.push_str("  \"sections\": [");
        for (i, s) in self.sections.iter().enumerate() {
            o.push_str(if i == 0 { "\n" } else { ",\n" });
            o.push_str(&format!("    {{\"title\": {}, \"rows\": [", q(&s.title)));
            for (j, r) in s.rows.iter().enumerate() {
                o.push_str(if j == 0 { "\n" } else { ",\n" });
                o.push_str(&format!(
                    "      {{\"key\": {}, \"value\": {}, \"mark\": {}}}",
                    q(&r.key),
                    q(&r.value),
                    q(r.mark.word())
                ));
            }
            o.push_str(if s.rows.is_empty() { "]}" } else { "\n    ]}" });
        }
        o.push_str(if self.sections.is_empty() {
            "]\n"
        } else {
            "\n  ]\n"
        });
        o.push_str("}\n");
        o.into_bytes()
    }

    /// The PDF, with the JSON data attached.
    pub fn to_pdf(&self) -> Vec<u8> {
        let name = format!(
            "{}.json",
            self.schema.split('/').next().unwrap_or("diagnostics")
        );
        pdf::render(self, &self.to_json(), &name)
    }

    /// Writes the PDF to `path` (".pdf" is added when missing) and returns where it went.
    pub fn write_pdf(&self, path: &Path) -> Result<PathBuf, String> {
        let mut path = path.to_path_buf();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            let mut name = path
                .file_name()
                .map(|n| n.to_os_string())
                .unwrap_or_default();
            name.push(".pdf");
            path.set_file_name(name);
        }
        std::fs::write(&path, self.to_pdf()).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

/// "<product>-diagnostics-YYYYMMDD-HHMM.pdf" (UTC), with the product's spaces as "-".
pub fn suggested_file_name(product: &str, now: SystemTime) -> String {
    let compact = time::compact(now);
    let product: String = product
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!(
        "{product}-diagnostics-{}-{}.pdf",
        &compact[..8],
        &compact[8..12]
    )
}

/// Shows `path` selected in the file manager (Explorer, Finder; on Linux its folder).
pub fn reveal(path: &Path) -> Result<(), String> {
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        // Explorer reads `/select,"<path>"` itself; the standard quoting of a path with spaces
        // (`"/select,C: b"`) makes it open Documents instead.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::raw_arg(
            &mut c,
            format!("/select,\"{}\"", path.display()),
        );
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg("-R").arg(path);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn gib(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
}

/// "1h 02m 03s", "4m 05s", "12.5 s".
pub fn duration(seconds: f64) -> String {
    let s = seconds.round() as u64;
    if s >= 3600 {
        format!("{}h {:02}m {:02}s", s / 3600, s / 60 % 60, s % 60)
    } else if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{seconds:.1} s")
    }
}

fn json_string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn sample() -> Report {
        let sys = System {
            os: "Windows 11 Pro 24H2 (build 26100.1)".into(),
            arch: "x86_64",
            cpu: "Test CPU".into(),
            threads: 16,
            simd: "AVX2".into(),
            memory: Some(32 << 30),
            host_file: "Ableton Live 12 Suite.exe".into(),
            host_name: Some("Ableton Live 12 Suite".into()),
            host_version: Some("12.1.5".into()),
            format: "VST3".into(),
        };
        let mut r = Report::at(
            "Test Plug",
            "1.0.0",
            UNIX_EPOCH + Duration::from_secs(1_795_000_000),
        );
        r.add_header(&sys, "release build").add_system(&sys);
        r.add_graphics(
            Some(&Graphics {
                adapter: "Test GPU".into(),
                backend: "Dx12".into(),
                device_type: "DiscreteGpu".into(),
                ..Default::default()
            }),
            &[("Language", "ja".into())],
        );
        let run = RunFacts {
            sample_rate: 48_000.0,
            max_block: 512,
            activations: 1,
            blocks: 9375,
            frames: 4_800_000,
            busy_ns: 2_000_000_000,
            peak_ppm: 180_000,
            ..Default::default()
        };
        r.add_run(
            "Instance 1 (this editor)",
            "Instance 1",
            &run,
            &[("Mode", "Natural".into())],
        );
        let t = SelfTest {
            checks: vec![Check::pass("Limiter", "ceiling held")],
            speed: Some(("Speed".into(), 120.0)),
        };
        r.add_self_test(&t, 10.0);
        r.note_if_clean("No problems found.");
        r
    }

    #[test]
    fn a_clean_report_reads_ok_and_its_json_is_whole() {
        let r = sample();
        assert_eq!(r.overall(), Mark::Ok);
        assert_eq!(r.findings[0].1, "No problems found.");
        assert_eq!(r.schema, "test-plug-diagnostics/1");
        let json = String::from_utf8(r.to_json()).unwrap();
        assert!(
            json.contains("\"result\": \"ok\"") && json.contains("Ableton Live 12 Suite 12.1.5")
        );
        // balanced brackets, no trailing commas
        assert_eq!(json.matches('{').count(), json.matches('}').count());
        assert!(!json.contains(",\n  ]") && !json.contains(",]"));
    }

    #[test]
    fn the_pdf_is_well_formed() {
        let r = sample();
        let pdf = r.to_pdf();
        assert!(pdf.starts_with(b"%PDF-1.7") && pdf.ends_with(b"%%EOF\n"));
        // the xref offsets point at the objects
        let tail = String::from_utf8_lossy(&pdf[pdf.len() - 40..]).into_owned();
        let xref_at: usize = tail
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(pdf[xref_at..].starts_with(b"xref"));
        let table = String::from_utf8_lossy(&pdf[xref_at..]).into_owned();
        for (n, line) in table
            .lines()
            .skip(3)
            .take_while(|l| l.ends_with(" n "))
            .enumerate()
        {
            let at: usize = line[..10].parse().unwrap();
            assert!(
                pdf[at..].starts_with(format!("{} 0 obj", n + 1).as_bytes()),
                "object {}",
                n + 1
            );
        }
    }

    #[test]
    fn problems_become_findings() {
        let mut r = Report::new("X", "1");
        let run = RunFacts {
            sample_rate: 48_000.0,
            activations: 1,
            blocks: 10,
            frames: 4800,
            busy_ns: 1,
            overruns: 3,
            non_finite: 1,
            checks_output: true,
            ..Default::default()
        };
        r.add_run("Instance 1", "Instance 1", &run, &[]);
        r.add_graphics(
            Some(&Graphics {
                cpu_fallback: true,
                ..Default::default()
            }),
            &[],
        );
        r.add_self_test(
            &SelfTest {
                checks: vec![Check::fail("Band", "non-finite output")],
                speed: Some(("Speed".into(), 4.0)),
            },
            10.0,
        );
        r.note_if_clean("clean");
        assert_eq!(r.overall(), Mark::Fail);
        assert!(r.findings.iter().all(|(_, t)| t != "clean"));
        assert!(
            r.findings
                .iter()
                .any(|(m, t)| *m == Mark::Warn && t.contains("longer than real time"))
        );
        assert!(
            r.findings
                .iter()
                .any(|(m, t)| *m == Mark::Warn && t.contains("CPU"))
        );
        assert!(
            r.findings
                .iter()
                .any(|(m, t)| *m == Mark::Warn && t.contains("4x real time"))
        );
        assert!(
            r.findings
                .iter()
                .any(|(m, t)| *m == Mark::Fail && t.contains("NaN"))
        );
    }

    #[test]
    fn file_names_and_json_strings() {
        let t = UNIX_EPOCH + Duration::from_secs(1_763_683_200 + 3600 + 120);
        assert_eq!(
            suggested_file_name("Athena-LX", t),
            "Athena-LX-diagnostics-20251121-0102.pdf"
        );
        assert_eq!(
            suggested_file_name("My Plug", t),
            "My-Plug-diagnostics-20251121-0102.pdf"
        );
        assert_eq!(json_string("a\"b\\c\nd\u{1}"), "\"a\\\"b\\\\c\\nd\\u0001\"");
    }

    #[test]
    fn writes_with_the_extension() {
        let dir = std::env::temp_dir().join(format!("ferritron-diag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let written = sample().write_pdf(&dir.join("report")).unwrap();
        assert_eq!(written.extension().unwrap(), "pdf");
        assert!(std::fs::read(&written).unwrap().starts_with(b"%PDF"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_log_and_the_text_form() {
        ferritron_core::log::record(
            "gpu-view",
            "no GPU adapter can present to this window, so the editor draws on the CPU",
        );
        let mut r = sample();
        r.add_log(50);
        let log = r
            .sections
            .iter()
            .find(|s| s.title == "Log")
            .expect("a Log section");
        assert!(
            log.rows
                .iter()
                .any(|row| row.value.contains("[gpu-view] no GPU adapter"))
        );
        let text = r.to_text();
        assert!(text.starts_with(&r.title));
        assert!(text.contains("== Log ==") && text.contains("[gpu-view] no GPU adapter"));
        assert!(text.contains("Result: "));
        assert!(r.to_pdf().starts_with(b"%PDF"));
    }
}
