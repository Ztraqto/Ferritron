//! A small PDF writer for the diagnostic report: A4 pages, the standard Helvetica fonts (nothing embedded, so the
//! text is Latin; other characters become "?"), filled rectangles, and the report's data attached as a JSON file.
//! No dependencies: the file is written by hand (PDF 1.7, uncompressed).

use super::{Mark, Report};

const PAGE_W: f64 = 595.28;
const PAGE_H: f64 = 841.89;
const MARGIN: f64 = 46.0;
const KEY_W: f64 = 150.0;
const MARK_W: f64 = 40.0;
const LINE: f64 = 12.5;
const BODY: f64 = 9.0;

/// Helvetica and Helvetica-Bold advance widths (1/1000 em) for 0x20..=0x7E (Adobe's AFM metrics).
const HELV: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const HELV_BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];

/// A character as a WinAnsiEncoding byte ("?" when the encoding has none).
fn win_ansi(c: char) -> u8 {
    match c {
        ' '..='~' => c as u8,
        '\u{a0}'..='\u{ff}' => c as u32 as u8,
        '€' => 0x80,
        '…' => 0x85,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '™' => 0x99,
        '\t' => b' ',
        _ => b'?',
    }
}

fn encode(s: &str) -> Vec<u8> {
    s.chars().map(win_ansi).collect()
}

fn width(s: &[u8], bold: bool, size: f64) -> f64 {
    let table = if bold { &HELV_BOLD } else { &HELV };
    let units: u32 = s
        .iter()
        .map(|&b| match b {
            0x20..=0x7e => u32::from(table[(b - 0x20) as usize]),
            0xb7 => 278,
            _ => 556,
        })
        .sum();
    f64::from(units) * size / 1000.0
}

/// Breaks `s` into lines no wider than `max` (at spaces; a word longer than a line is cut).
fn wrap(s: &str, bold: bool, size: f64, max: f64) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    for para in s.split('\n') {
        let mut line: Vec<u8> = Vec::new();
        for word in encode(para).split(|&b| b == b' ') {
            let mut word = word.to_vec();
            let candidate = if line.is_empty() {
                word.clone()
            } else {
                [line.as_slice(), b" ", word.as_slice()].concat()
            };
            if width(&candidate, bold, size) <= max {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            while width(&word, bold, size) > max && word.len() > 1 {
                let mut cut = word.len() - 1;
                while cut > 1 && width(&word[..cut], bold, size) > max {
                    cut -= 1;
                }
                lines.push(word[..cut].to_vec());
                word = word[cut..].to_vec();
            }
            line = word;
        }
        lines.push(line);
    }
    lines
}

/// A PDF string literal of WinAnsi bytes.
fn literal(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() + 2);
    out.push('(');
    for &b in bytes {
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out.push(')');
    out
}

fn text_literal(s: &str) -> String {
    literal(&encode(s))
}

#[derive(Clone, Copy)]
struct Rgb(f64, f64, f64);

const INK: Rgb = Rgb(0.11, 0.11, 0.13);
const GREY: Rgb = Rgb(0.40, 0.40, 0.43);
const LIGHT: Rgb = Rgb(0.955, 0.952, 0.94);
const RULE: Rgb = Rgb(0.84, 0.83, 0.80);

fn mark_color(m: Mark) -> Rgb {
    match m {
        Mark::Ok => Rgb(0.13, 0.55, 0.27),
        Mark::Warn => Rgb(0.80, 0.50, 0.02),
        Mark::Fail => Rgb(0.78, 0.16, 0.16),
        Mark::Info => GREY,
    }
}

fn mark_label(m: Mark) -> &'static str {
    match m {
        Mark::Ok => "OK",
        Mark::Warn => "CHECK",
        Mark::Fail => "FAIL",
        Mark::Info => "",
    }
}

/// The pages being laid out (content streams).
struct Pages {
    done: Vec<String>,
    cur: String,
    y: f64,
}

impl Pages {
    fn new() -> Self {
        Self {
            done: Vec::new(),
            cur: String::new(),
            y: PAGE_H - MARGIN,
        }
    }

    fn text(&mut self, x: f64, y: f64, bytes: &[u8], bold: bool, size: f64, c: Rgb) {
        self.cur.push_str(&format!(
            "BT /{} {size:.1} Tf {:.3} {:.3} {:.3} rg {x:.2} {y:.2} Td {} Tj ET\n",
            if bold { "F2" } else { "F1" },
            c.0,
            c.1,
            c.2,
            literal(bytes)
        ));
    }

    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, c: Rgb) {
        self.cur.push_str(&format!(
            "{:.3} {:.3} {:.3} rg {x:.2} {y:.2} {w:.2} {h:.2} re f\n",
            c.0, c.1, c.2
        ));
    }

    /// Room for `h` more points on this page, or a new page.
    fn need(&mut self, h: f64) {
        if self.y - h < MARGIN + 24.0 {
            self.done.push(std::mem::take(&mut self.cur));
            self.y = PAGE_H - MARGIN;
        }
    }

    fn finish(mut self) -> Vec<String> {
        self.done.push(self.cur);
        self.done
    }
}

/// Lays the report out and writes the PDF (with `json` attached as `attachment_name`).
pub fn render(report: &Report, json: &[u8], attachment_name: &str) -> Vec<u8> {
    let mut pg = Pages::new();
    let content_w = PAGE_W - 2.0 * MARGIN;

    // Title.
    let [ar, ag, ab] = report.accent;
    pg.rect(0.0, PAGE_H - 8.0, PAGE_W, 8.0, Rgb(ar, ag, ab));
    pg.text(MARGIN, pg.y - 14.0, &encode(&report.title), true, 20.0, INK);
    pg.y -= 32.0;
    for line in wrap(&report.subtitle(), false, BODY, content_w) {
        pg.text(MARGIN, pg.y, &line, false, BODY, GREY);
        pg.y -= LINE;
    }
    pg.y -= 10.0;

    // Summary box: the overall result and the findings.
    let overall = report.overall();
    let finding_lines: Vec<(Mark, Vec<Vec<u8>>)> = report
        .findings
        .iter()
        .map(|(m, t)| (*m, wrap(t, false, BODY, content_w - 34.0)))
        .collect();
    let box_h = 30.0
        + finding_lines
            .iter()
            .map(|(_, l)| l.len() as f64 * LINE + 2.0)
            .sum::<f64>()
        + 8.0;
    pg.need(box_h);
    let top = pg.y;
    pg.rect(MARGIN, top - box_h, content_w, box_h, LIGHT);
    pg.rect(MARGIN, top - box_h, 4.0, box_h, mark_color(overall));
    let verdict = match overall {
        Mark::Ok => "Result: no problems found",
        Mark::Warn => "Result: some items need a look",
        Mark::Fail => "Result: problems found",
        Mark::Info => "Result",
    };
    pg.text(
        MARGIN + 14.0,
        top - 19.0,
        &encode(verdict),
        true,
        11.5,
        mark_color(overall),
    );
    let mut y = top - 36.0;
    for (m, lines) in &finding_lines {
        pg.rect(MARGIN + 16.0, y + 1.5, 5.0, 5.0, mark_color(*m));
        for l in lines {
            pg.text(MARGIN + 30.0, y, l, false, BODY, INK);
            y -= LINE;
        }
        y -= 2.0;
    }
    pg.y = top - box_h - 18.0;

    // Sections.
    for section in &report.sections {
        pg.need(46.0);
        pg.text(MARGIN, pg.y, &encode(&section.title), true, 11.5, INK);
        pg.y -= 6.0;
        pg.rect(MARGIN, pg.y, content_w, 0.7, RULE);
        pg.y -= 13.0;
        for row in &section.rows {
            let value_w = content_w - KEY_W - MARK_W;
            let keys = wrap(&row.key, false, BODY, KEY_W - 8.0);
            let values = wrap(&row.value, false, BODY, value_w);
            let n = keys.len().max(values.len()).max(1);
            pg.need(n as f64 * LINE + 3.0);
            let y0 = pg.y;
            for (i, k) in keys.iter().enumerate() {
                pg.text(MARGIN, y0 - i as f64 * LINE, k, false, BODY, GREY);
            }
            for (i, v) in values.iter().enumerate() {
                pg.text(MARGIN + KEY_W, y0 - i as f64 * LINE, v, false, BODY, INK);
            }
            let label = mark_label(row.mark);
            if !label.is_empty() {
                let lb = encode(label);
                let w = width(&lb, true, 7.5);
                pg.text(
                    PAGE_W - MARGIN - w,
                    y0,
                    &lb,
                    true,
                    7.5,
                    mark_color(row.mark),
                );
            }
            pg.y -= n as f64 * LINE + 3.0;
        }
        pg.y -= 12.0;
    }
    let pages = pg.finish();

    // Footers, now that the page count is known.
    let total = pages.len();
    let pages: Vec<String> = pages
        .into_iter()
        .enumerate()
        .map(|(i, mut c)| {
            let left = format!("{} - Report ID {}", report.product_line(), report.id);
            let right = format!("Page {} of {total}", i + 1);
            c.push_str(&format!(
                "{:.3} {:.3} {:.3} rg {MARGIN:.2} {:.2} {:.2} 0.6 re f\n",
                RULE.0,
                RULE.1,
                RULE.2,
                MARGIN + 14.0,
                content_w
            ));
            c.push_str(&format!(
                "BT /F1 7.5 Tf {:.3} {:.3} {:.3} rg {MARGIN:.2} {:.2} Td {} Tj ET\n",
                GREY.0,
                GREY.1,
                GREY.2,
                MARGIN,
                text_literal(&left)
            ));
            let rw = width(&encode(&right), false, 7.5);
            c.push_str(&format!(
                "BT /F1 7.5 Tf {:.3} {:.3} {:.3} rg {:.2} {:.2} Td {} Tj ET\n",
                GREY.0,
                GREY.1,
                GREY.2,
                PAGE_W - MARGIN - rw,
                MARGIN,
                text_literal(&right)
            ));
            c
        })
        .collect();

    // Objects: 1 catalog, 2 pages, 3-4 fonts, 5 info, 6 attachment, 7 its file spec, then page + content pairs.
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let page_ids: Vec<usize> = (0..pages.len()).map(|i| 8 + i * 2).collect();
    let attach = text_literal(attachment_name);
    objects.push(format!("<< /Type /Catalog /Pages 2 0 R /Names << /EmbeddedFiles << /Names [{attach} 7 0 R] >> >> >>").into_bytes());
    let kids = page_ids
        .iter()
        .map(|i| format!("{i} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).into_bytes());
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    objects.push(
        format!(
            "<< /Title {} /Subject {} /Producer {} /CreationDate {} >>",
            text_literal(&report.title),
            text_literal(&format!("Report ID {}", report.id)),
            text_literal(&report.product_line()),
            text_literal(&format!("D:{}Z", crate::time::compact(report.created)))
        )
        .into_bytes(),
    );
    let mut ef = format!(
        "<< /Type /EmbeddedFile /Subtype /application#2Fjson /Length {} >>\nstream\n",
        json.len()
    )
    .into_bytes();
    ef.extend_from_slice(json);
    ef.extend_from_slice(b"\nendstream");
    objects.push(ef);
    objects.push(format!("<< /Type /Filespec /F {attach} /UF {attach} /Desc (Machine-readable report data) /EF << /F 6 0 R >> >>").into_bytes());
    for (i, content) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                page_ids[i] + 1
            )
            .into_bytes(),
        );
        let mut s = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        s.extend_from_slice(content.as_bytes());
        s.extend_from_slice(b"\nendstream");
        objects.push(s);
    }

    let mut out: Vec<u8> = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_and_escapes() {
        let lines = wrap(
            "a (very) long line of words that will not fit",
            false,
            9.0,
            60.0,
        );
        assert!(lines.len() > 2);
        assert_eq!(literal(b"(x)\\"), "(\\(x\\)\\\\)");
        assert_eq!(encode("日本"), b"??");
        assert_eq!(literal(&encode("é")), "(\\351)");
    }
}
