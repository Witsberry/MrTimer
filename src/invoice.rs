//! Client invoices as PDF: the business profile from preferences, the
//! project's client and billing details, and the time worked in a period.

use crate::model::{self, Data, Id, InvoiceProfile, Kind};
use crate::pdf::{Doc, Face, H, Image, W};
use crate::timefmt;
use base64::Engine;
use chrono::NaiveDate;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grouping {
    /// One line per time entry.
    Entry,
    /// One line per day.
    Day,
    /// One line for the whole period.
    Single,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub project: Id,
    /// Inclusive.
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub unpaid_only: bool,
    pub grouping: Grouping,
    pub number: String,
    pub issue: NaiveDate,
    pub due: NaiveDate,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub date: Option<NaiveDate>,
    pub desc: String,
    pub hours: f64,
    pub amount: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Totals {
    pub hours: f64,
    pub subtotal: f64,
    pub tax: f64,
    pub total: f64,
}

fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The billable lines and the entries they cover.
pub fn lines(d: &Data, o: &Options) -> (Vec<Line>, Vec<Id>, Totals) {
    let Some(p) = d.project(&Some(o.project.clone())) else { return (Vec::new(), Vec::new(), Totals::default()) };
    let mut es: Vec<&model::Entry> = d
        .live_entries()
        .filter(|e| e.kind == Kind::Work && e.project.as_deref() == Some(o.project.as_str()) && e.end.is_some())
        .filter(|e| {
            let day = model::to_local(e.start).date_naive();
            day >= o.from && day <= o.to
        })
        .filter(|e| !o.unpaid_only || !e.paid)
        .collect();
    es.sort_by_key(|e| e.start);
    let now = model::now_s();
    let hours = |e: &model::Entry| e.secs(now) as f64 / 3600.0;
    let mut out: Vec<Line> = Vec::new();
    match o.grouping {
        Grouping::Entry => {
            for e in &es {
                let h = hours(e);
                out.push(Line {
                    date: Some(model::to_local(e.start).date_naive()),
                    desc: if e.note.trim().is_empty() { p.name.clone() } else { e.note.trim().to_owned() },
                    hours: h,
                    amount: cents(h * p.rate),
                });
            }
        }
        Grouping::Day => {
            for e in &es {
                let day = model::to_local(e.start).date_naive();
                let note = e.note.trim();
                match out.last_mut() {
                    Some(l) if l.date == Some(day) => {
                        l.hours += hours(e);
                        if !note.is_empty() && !l.desc.split("; ").any(|x| x == note) {
                            l.desc = if l.desc == p.name { note.to_owned() } else { format!("{}; {note}", l.desc) };
                        }
                    }
                    _ => out.push(Line { date: Some(day), desc: if note.is_empty() { p.name.clone() } else { note.to_owned() }, hours: hours(e), amount: 0.0 }),
                }
            }
            for l in &mut out {
                l.amount = cents(l.hours * p.rate);
            }
        }
        Grouping::Single => {
            let h: f64 = es.iter().map(|e| hours(e)).sum();
            if !es.is_empty() {
                out.push(Line {
                    date: None,
                    desc: format!("{} · {} – {}", p.name, o.from.format("%-d %b %Y"), o.to.format("%-d %b %Y")),
                    hours: h,
                    amount: cents(h * p.rate),
                });
            }
        }
    }
    let prof = &d.prefs.invoice;
    let subtotal = cents(out.iter().map(|l| l.amount).sum());
    let tax = if prof.tax_rate > 0.0 { cents(subtotal * prof.tax_rate / 100.0) } else { 0.0 };
    let t = Totals { hours: out.iter().map(|l| l.hours).sum(), subtotal, tax, total: cents(subtotal + tax) };
    (out, es.iter().map(|e| e.id.clone()).collect(), t)
}

pub fn next_number(p: &InvoiceProfile) -> String {
    format!("{}{:04}", p.prefix, p.next_number.max(1))
}

/// Logo bytes from the profile, if any.
pub fn logo_bytes(p: &InvoiceProfile) -> Option<Vec<u8>> {
    if p.logo.is_empty() {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(&p.logo).ok()
}

const INK: [f32; 3] = [0.09, 0.10, 0.12];
const MUTED: [f32; 3] = [0.42, 0.44, 0.48];
const RULE: [f32; 3] = [0.88, 0.89, 0.90];
const SOFT: [f32; 3] = [0.965, 0.968, 0.972];

const M: f32 = 48.0; // page margin
const BOTTOM: f32 = H - 72.0; // last usable baseline before the footer

/// The finished PDF.
pub fn render(d: &Data, o: &Options) -> Result<Vec<u8>, String> {
    let p = d.project(&Some(o.project.clone())).ok_or("Project not found")?;
    let prof = &d.prefs.invoice;
    let cur = d.currency_of(p).to_owned();
    let (lines, _, t) = lines(d, o);
    if lines.is_empty() {
        return Err("No billable time in this period".into());
    }
    let money = |v: f64| timefmt::money(v, &cur);
    let mut doc = Doc::new();
    if let Some(img) = logo_bytes(prof).and_then(|b| Image::from_bytes(&b)) {
        doc.set_image(img);
    }
    let mut pg = doc.add_page();
    let right = W - M;

    // Header: logo (or business name) left, INVOICE and number right.
    let mut y = M;
    let (_, lh) = doc.image(pg, M, y, 170.0, 60.0);
    if lh == 0.0 && !prof.business.is_empty() {
        let name = fit(&doc, prof.business.trim(), Face::Bold, 20.0, 260.0);
        doc.text(pg, M, y + 22.0, &name, Face::Bold, 20.0, INK);
    }
    doc.text_right(pg, right, y + 24.0, "INVOICE", Face::Bold, 26.0, INK);
    let number = fit(&doc, o.number.trim(), Face::Regular, 11.0, 220.0);
    doc.text_right(pg, right, y + 44.0, &number, Face::Regular, 11.0, MUTED);
    y += 64.0f32.max(lh) + 26.0;

    // From / Bill to.
    let col2 = M + (right - M) / 2.0 + 10.0;
    let block = |doc: &mut Doc, pg: usize, x: f32, y0: f32, label: &str, name: &str, rest: &[String]| -> f32 {
        let mut y = y0;
        doc.text(pg, x, y, label, Face::Bold, 8.5, MUTED);
        y += 16.0;
        if !name.is_empty() {
            for l in doc.wrap(name, Face::Bold, 11.5, 230.0).into_iter().take(2) {
                doc.text(pg, x, y, &l, Face::Bold, 11.5, INK);
                y += 15.0;
            }
        }
        // The address blocks share the first page with the table: cap them.
        let lines: Vec<String> =
            rest.iter().filter(|s| !s.trim().is_empty()).flat_map(|s| doc.wrap(s.trim(), Face::Regular, 9.5, 230.0)).take(MAX_BLOCK_LINES).collect();
        for l in lines {
            doc.text(pg, x, y, &l, Face::Regular, 9.5, MUTED);
            y += 13.0;
        }
        y
    };
    let mut from_rest: Vec<String> = prof.address.lines().map(str::to_owned).collect();
    from_rest.push(prof.email.clone());
    from_rest.push(prof.phone.clone());
    if !prof.tax_id.trim().is_empty() {
        from_rest.push(format!("Tax ID: {}", prof.tax_id.trim()));
    }
    let to_name = if p.client.trim().is_empty() { p.name.clone() } else { p.client.trim().to_owned() };
    let to_rest: Vec<String> = p.bill_to.lines().map(str::to_owned).collect();
    let y1 = block(&mut doc, pg, M, y, "FROM", &prof.business, &from_rest);
    let y2 = block(&mut doc, pg, col2, y, "BILL TO", &to_name, &to_rest);
    y = y1.max(y2) + 18.0;

    // Key facts band.
    doc.rect(pg, M, y, right - M, 52.0, SOFT);
    let facts = [
        ("ISSUED", o.issue.format("%-d %b %Y").to_string()),
        ("DUE", o.due.format("%-d %b %Y").to_string()),
        ("PROJECT", p.name.clone()),
        ("AMOUNT DUE", money(t.total)),
    ];
    let cw = (right - M) / 4.0;
    for (i, (k, v)) in facts.iter().enumerate() {
        let x = M + 14.0 + cw * i as f32;
        doc.text(pg, x, y + 20.0, k, Face::Bold, 8.0, MUTED);
        let v = doc.wrap(v, Face::Bold, 11.0, cw - 20.0).into_iter().next().unwrap_or_default();
        doc.text(pg, x, y + 37.0, &v, Face::Bold, 11.0, INK);
    }
    y += 52.0 + 26.0;

    // Table.
    let c_amount = right;
    let c_rate = right - 90.0;
    let c_hours = right - 170.0;
    let c_date = M;
    let show_date = lines.iter().any(|l| l.date.is_some());
    let c_desc = if show_date { M + 78.0 } else { M };
    let desc_w = c_hours - 50.0 - c_desc;
    let header = |doc: &mut Doc, pg: usize, y: f32| -> f32 {
        if show_date {
            doc.text(pg, c_date, y, "DATE", Face::Bold, 8.0, MUTED);
        }
        doc.text(pg, c_desc, y, "DESCRIPTION", Face::Bold, 8.0, MUTED);
        doc.text_right(pg, c_hours, y, "HOURS", Face::Bold, 8.0, MUTED);
        doc.text_right(pg, c_rate, y, "RATE", Face::Bold, 8.0, MUTED);
        doc.text_right(pg, c_amount, y, "AMOUNT", Face::Bold, 8.0, MUTED);
        doc.hline(pg, M, right, y + 8.0, 0.8, INK);
        y + 24.0
    };
    // Don't leave the header alone at the bottom of the page.
    let first_need = lines.first().map(|l| 13.0 * doc.wrap(&l.desc, Face::Regular, 9.5, desc_w).len().min(MAX_ROW_LINES) as f32 + 10.0).unwrap_or(0.0);
    if y + 24.0 + first_need > BOTTOM {
        pg = doc.add_page();
        y = M + 10.0;
    }
    y = header(&mut doc, pg, y);
    let rate_txt = format!("{}/h", money(p.rate));
    for l in &lines {
        let mut desc = doc.wrap(&l.desc, Face::Regular, 9.5, desc_w);
        // One row must fit on a page.
        if desc.len() > MAX_ROW_LINES {
            desc.truncate(MAX_ROW_LINES);
            if let Some(last) = desc.last_mut() {
                last.push('…');
            }
        }
        let need = 13.0 * desc.len() as f32 + 10.0;
        if y + need > BOTTOM {
            pg = doc.add_page();
            y = header(&mut doc, pg, M + 10.0);
        }
        if let Some(dt) = l.date {
            doc.text(pg, c_date, y, &dt.format("%-d %b %Y").to_string(), Face::Regular, 9.5, MUTED);
        }
        for (i, dl) in desc.iter().enumerate() {
            doc.text(pg, c_desc, y + 13.0 * i as f32, dl, Face::Regular, 9.5, INK);
        }
        doc.text_right(pg, c_hours, y, &format!("{:.2}", l.hours), Face::Regular, 9.5, INK);
        doc.text_right(pg, c_rate, y, &rate_txt, Face::Regular, 9.5, MUTED);
        doc.text_right(pg, c_amount, y, &money(l.amount), Face::Regular, 9.5, INK);
        y += 13.0 * (desc.len() as f32 - 1.0);
        doc.hline(pg, M, right, y + 8.0, 0.5, RULE);
        y += 22.0;
    }

    // Totals.
    let mut rows: Vec<(String, String, bool)> = vec![("Subtotal".into(), money(t.subtotal), false)];
    if prof.tax_rate > 0.0 {
        let label = if prof.tax_label.trim().is_empty() { "Tax" } else { prof.tax_label.trim() };
        rows.push((format!("{label} ({}%)", trim_num(prof.tax_rate)), money(t.tax), false));
    }
    rows.push(("Total".into(), money(t.total), true));
    if y + 26.0 * rows.len() as f32 + 10.0 > BOTTOM {
        pg = doc.add_page();
        y = M + 10.0;
    }
    y += 6.0;
    let lx = right - 220.0;
    for (k, v, strong) in &rows {
        if *strong {
            doc.hline(pg, lx, right, y - 12.0, 0.8, INK);
            y += 4.0;
            doc.text(pg, lx, y, k, Face::Bold, 12.0, INK);
            doc.text_right(pg, right, y, v, Face::Bold, 14.0, INK);
        } else {
            doc.text(pg, lx, y, k, Face::Regular, 9.5, MUTED);
            doc.text_right(pg, right, y, v, Face::Regular, 9.5, INK);
        }
        y += 22.0;
    }
    doc.text(pg, M, y - 22.0, &format!("{:.2} hours", t.hours), Face::Regular, 9.5, MUTED);
    y += 14.0;

    // Payment details and notes.
    for (label, body) in [("PAYMENT DETAILS", prof.payment.as_str()), ("NOTES", o.notes.as_str())] {
        if body.trim().is_empty() {
            continue;
        }
        let ls = doc.wrap(body.trim(), Face::Regular, 9.5, right - M);
        // Keep the label with at least a few lines; long text flows on.
        if y + 18.0 + 13.0 * ls.len().min(4) as f32 > BOTTOM {
            pg = doc.add_page();
            y = M + 10.0;
        }
        doc.text(pg, M, y, label, Face::Bold, 8.0, MUTED);
        y += 15.0;
        for l in ls {
            if y > BOTTOM {
                pg = doc.add_page();
                y = M + 10.0;
            }
            doc.text(pg, M, y, &l, Face::Regular, 9.5, INK);
            y += 13.0;
        }
        y += 14.0;
    }

    // Footer on every page.
    let n = doc.page_count();
    for i in 0..n {
        doc.hline(i, M, right, H - 50.0, 0.5, RULE);
        if !prof.footer.trim().is_empty() {
            let f = doc.wrap(prof.footer.trim(), Face::Regular, 8.5, right - M - 80.0).into_iter().next().unwrap_or_default();
            doc.text(i, M, H - 34.0, &f, Face::Regular, 8.5, MUTED);
        }
        let pn = if n > 1 { format!("{number} · {}/{}", i + 1, n) } else { number.clone() };
        doc.text_right(i, right, H - 34.0, &pn, Face::Regular, 8.5, MUTED);
    }
    Ok(doc.finish(&format!("Invoice {}", o.number)))
}

const MAX_BLOCK_LINES: usize = 12;
const MAX_ROW_LINES: usize = 30;

/// The text cut to one line of at most `max` points, with an ellipsis.
fn fit(doc: &Doc, text: &str, f: Face, size: f32, max: f32) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if doc.width(&flat, f, size) <= max {
        return flat;
    }
    let mut out = String::new();
    for c in flat.chars() {
        if doc.width(&format!("{out}{c}…"), f, size) > max {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

fn trim_num(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invoice_lines_and_pdf() {
        let mut d = Data::default();
        let pid = d.add_project("Website");
        {
            let p = d.project_mut(&pid).unwrap();
            p.rate = 80.0;
            p.client = "ශ්‍රී ලංකා ගුවන් සේවය".into();
            p.bill_to = "1 Main St\nகொழும்பு 03".into();
        }
        d.prefs.invoice.business = "Studio Zoë".into();
        d.prefs.invoice.tax_rate = 20.0;
        let day = NaiveDate::from_ymd_opt(2026, 3, 2).unwrap();
        let t0 = model::local_ts(day, 9, 0);
        for (i, note) in ["Design", "Build", "Design"].iter().enumerate() {
            let note = if i == 1 { &"Build · வலைத்தளம்" } else { note };
            d.start(Kind::Work, Some(pid.clone()), (*note).into(), t0 + i as i64 * 7200);
            d.stop(t0 + i as i64 * 7200 + 5400);
        }
        let mut o = Options {
            project: pid.clone(),
            from: day,
            to: day,
            unpaid_only: true,
            grouping: Grouping::Entry,
            number: "INV-0001".into(),
            issue: day,
            due: day,
            notes: "Thanks".into(),
        };
        let (l, ids, t) = lines(&d, &o);
        assert_eq!(l.len(), 3);
        assert_eq!(ids.len(), 3);
        assert_eq!(t.subtotal, 360.0);
        assert_eq!(t.tax, 72.0);
        assert_eq!(t.total, 432.0);
        o.grouping = Grouping::Day;
        let (l, _, _) = lines(&d, &o);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].desc, "Design; Build · வலைத்தளம்");
        d.prefs.invoice.address = "12 Harbour Road\nColombo 03, Sri Lanka".into();
        d.prefs.invoice.email = "hello@studio.example".into();
        d.prefs.invoice.payment = "Bank: Example Bank · Account 0012 3456 789 · SWIFT EXAMPLKX".into();
        let pdf = render(&d, &o).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        // Many lines spill onto more pages without failing.
        for i in 0..80 {
            d.start(Kind::Work, Some(pid.clone()), format!("Task {i}"), t0 + 30_000 + i * 600);
            d.stop(t0 + 30_000 + i * 600 + 300);
        }
        o.grouping = Grouping::Entry;
        assert!(render(&d, &o).unwrap().len() > pdf.len());
    }

    #[test]
    fn hostile_and_extreme_input() {
        let mut d = Data::default();
        let pid = d.add_project("P");
        d.project_mut(&pid).unwrap().rate = 50.0;
        // Values that might arrive through sync from a broken client.
        d.prefs.invoice.tax_rate = f64::NAN;
        d.prefs.invoice.terms_days = u32::MAX;
        d.prefs.invoice.next_number = u32::MAX;
        d.prefs.invoice.logo = "not base64 !!!".into();
        d.normalize();
        assert_eq!(d.prefs.invoice.tax_rate, 0.0);
        assert_eq!(d.prefs.invoice.terms_days, model::MAX_TERMS_DAYS);
        assert_eq!(d.prefs.invoice.next_number, model::MAX_INVOICE_NUMBER);

        let day = NaiveDate::from_ymd_opt(2026, 3, 2).unwrap();
        let t0 = model::local_ts(day, 9, 0);
        let huge = "word ".repeat(5000) + &"x".repeat(3000);
        d.start(Kind::Work, Some(pid.clone()), format!("ක ශ 你好 🙂 \t\u{0}{huge}"), t0);
        d.stop(t0 + 3600);
        d.prefs.invoice.business = "B".repeat(500);
        d.prefs.invoice.address = "line\n".repeat(200);
        d.prefs.invoice.payment = "pay ".repeat(20_000);
        let o = Options {
            project: pid.clone(),
            from: day,
            to: day,
            unpaid_only: false,
            grouping: Grouping::Entry,
            number: "N".repeat(400),
            issue: day,
            due: day,
            notes: "n\n".repeat(500),
        };
        let pdf = render(&d, &o).unwrap();
        assert!(pdf.starts_with(b"%PDF") && pdf.ends_with(b"%%EOF\n"));

        // Nothing billable: a clear error, not an empty invoice.
        let mut empty = o.clone();
        empty.from = day + chrono::Duration::days(10);
        empty.to = empty.from;
        assert!(render(&d, &empty).is_err());
        // Unknown project.
        empty.project = "missing".into();
        assert!(render(&d, &empty).is_err());
    }
}
