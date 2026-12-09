//! Minimal .xlsx writer: two sheets (Entries, Summary), bold headers, real
//! numbers. An .xlsx is a zip of XML files; we write an uncompressed zip by
//! hand rather than pull in a zip + spreadsheet stack.

use crate::model::{self, Data, Kind, now_s};
use std::collections::HashMap;
use std::path::Path;

enum Cell {
    S(String),
    N(f64),
}

fn esc(s: &str) -> String {
    // Valid XML only, and Excel's 32,767-character cell limit.
    s.chars()
        .filter(|c| (!c.is_control() || *c == '\n' || *c == '\t') && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
        .take(32_000)
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn col(i: usize) -> String {
    let mut n = i + 1;
    let mut s = String::new();
    while n > 0 {
        let r = (n - 1) % 26;
        s.insert(0, (b'A' + r as u8) as char);
        n = (n - 1) / 26;
    }
    s
}

fn sheet(rows: &[Vec<Cell>], widths: &[f32]) -> String {
    let mut x = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols>"#,
    );
    for (i, w) in widths.iter().enumerate() {
        x += &format!(r#"<col min="{0}" max="{0}" width="{w}" customWidth="1"/>"#, i + 1);
    }
    x += "</cols><sheetData>";
    for (r, row) in rows.iter().enumerate() {
        x += &format!(r#"<row r="{}">"#, r + 1);
        for (c, cell) in row.iter().enumerate() {
            let rf = format!("{}{}", col(c), r + 1);
            let style = if r == 0 { r#" s="1""# } else { "" };
            match cell {
                Cell::S(s) => x += &format!(r#"<c r="{rf}" t="inlineStr"{style}><is><t xml:space="preserve">{}</t></is></c>"#, esc(s)),
                Cell::N(n) if n.is_finite() => x += &format!(r#"<c r="{rf}"{style}><v>{n}</v></c>"#),
                Cell::N(_) => x += &format!(r#"<c r="{rf}"{style}/>"#),
            }
        }
        x += "</row>";
    }
    x += "</sheetData></worksheet>";
    x
}

pub fn export(d: &Data, path: &Path, range: Option<(i64, i64)>) -> Result<usize, String> {
    let now = now_s();
    let head = ["Date", "Start", "End", "Hours", "Project", "Client", "Type", "Note", "Rate", "Currency", "Amount", "Paid"];
    let mut rows: Vec<Vec<Cell>> = vec![head.iter().map(|h| Cell::S((*h).into())).collect()];
    let mut summary: HashMap<Option<String>, (f64, f64)> = HashMap::new();
    for e in d.live_entries() {
        if let Some((a, b)) = range
            && (e.end_or(now) <= a || e.start >= b) {
                continue;
            }
        let s = model::to_local(e.start);
        let en = model::to_local(e.end_or(now));
        let p = d.project(&e.project);
        let hours = (e.secs(now) as f64 / 3600.0 * 100.0).round() / 100.0;
        let rate = p.map(|p| p.rate).unwrap_or(0.0);
        let amount = if e.kind == Kind::Work { (hours * rate * 100.0).round() / 100.0 } else { 0.0 };
        if e.kind == Kind::Work {
            let t = summary.entry(e.project.clone()).or_default();
            t.0 += hours;
            t.1 += amount;
        }
        rows.push(vec![
            Cell::S(s.format("%Y-%m-%d").to_string()),
            Cell::S(s.format("%H:%M").to_string()),
            Cell::S(en.format("%H:%M").to_string()),
            Cell::N(hours),
            Cell::S(p.map(|p| p.name.clone()).unwrap_or_default()),
            Cell::S(p.map(|p| p.client.clone()).unwrap_or_default()),
            Cell::S(if e.kind == Kind::Work { "Work" } else { "Break" }.into()),
            Cell::S(e.note.clone()),
            Cell::N(rate),
            Cell::S(p.map(|p| d.currency_of(p).to_owned()).unwrap_or_default()),
            Cell::N(amount),
            Cell::S(if e.paid { "Yes" } else { "No" }.into()),
        ]);
    }
    let n = rows.len() - 1;
    let mut sum_rows: Vec<Vec<Cell>> = vec![vec![Cell::S("Project".into()), Cell::S("Hours".into()), Cell::S("Amount".into()), Cell::S("Currency".into())]];
    let mut list: Vec<_> = summary.into_iter().collect();
    list.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    for (id, (h, amt)) in list {
        let pr = d.project(&id);
        let name = pr.map(|p| p.name.clone()).unwrap_or_else(|| "No project".into());
        let cur = pr.filter(|p| p.rate > 0.0).map(|p| d.currency_of(p).to_owned()).unwrap_or_default();
        sum_rows.push(vec![Cell::S(name), Cell::N((h * 100.0).round() / 100.0), Cell::N((amt * 100.0).round() / 100.0), Cell::S(cur)]);
    }

    let files: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.into()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.into()),
        ("xl/workbook.xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Entries" sheetId="1" r:id="rId1"/><sheet name="Summary" sheetId="2" r:id="rId2"/></sheets></workbook>"#.into()),
        ("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.into()),
        ("xl/styles.xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf fontId="0" xfId="0"/><xf fontId="1" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#.into()),
        ("xl/worksheets/sheet1.xml", sheet(&rows, &[12.0, 8.0, 8.0, 8.0, 24.0, 18.0, 8.0, 40.0, 8.0, 9.0, 10.0, 6.0])),
        ("xl/worksheets/sheet2.xml", sheet(&sum_rows, &[28.0, 10.0, 12.0, 9.0])),
    ];
    std::fs::write(path, zip_stored(&files)).map_err(|e| e.to_string())?;
    Ok(n)
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Zip archive with STORE (no compression) entries.
fn zip_stored(files: &[(&str, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let le16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, body) in files {
        let data = body.as_bytes();
        let crc = crc32(data);
        let off = out.len() as u32;
        le32(&mut out, 0x0403_4b50);
        le16(&mut out, 20);
        le16(&mut out, 0x0800); // UTF-8 names
        le16(&mut out, 0);
        le16(&mut out, 0);
        le16(&mut out, 0x21);
        le32(&mut out, crc);
        le32(&mut out, data.len() as u32);
        le32(&mut out, data.len() as u32);
        le16(&mut out, name.len() as u16);
        le16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        le32(&mut central, 0x0201_4b50);
        le16(&mut central, 20);
        le16(&mut central, 20);
        le16(&mut central, 0x0800);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0x21);
        le32(&mut central, crc);
        le32(&mut central, data.len() as u32);
        le32(&mut central, data.len() as u32);
        le16(&mut central, name.len() as u16);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le32(&mut central, 0);
        le32(&mut central, off);
        central.extend_from_slice(name.as_bytes());
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    le32(&mut out, 0x0605_4b50);
    le16(&mut out, 0);
    le16(&mut out, 0);
    le16(&mut out, files.len() as u16);
    le16(&mut out, files.len() as u16);
    le32(&mut out, cd_len);
    le32(&mut out, cd_off);
    le16(&mut out, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn columns() {
        assert_eq!(col(0), "A");
        assert_eq!(col(25), "Z");
        assert_eq!(col(26), "AA");
    }
}
