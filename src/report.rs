//! Printable timesheet as a self-contained HTML page. The browser's
//! "Save as PDF" turns it into an invoice attachment; no PDF library needed.

use crate::model::{self, Data, Kind, now_s};
use crate::timefmt;
use std::fmt::Write;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn html(d: &Data, a: i64, b: i64, title: &str, h24: bool) -> String {
    let now = now_s();
    let mut entries: Vec<&model::Entry> =
        d.live_entries().filter(|e| e.kind == Kind::Work && e.end_or(now) > a && e.start < b).collect();
    entries.sort_by_key(|e| e.start);
    let st = d.stats(a, b, now);

    let mut rows = String::new();
    let mut last_day = None;
    for e in &entries {
        let s = model::to_local(e.start);
        let day = s.date_naive();
        let p = d.project(&e.project);
        let secs = e.secs_in(a, b, now);
        let amt = p.map(|p| secs as f64 / 3600.0 * p.rate).unwrap_or(0.0);
        let date_cell = if last_day != Some(day) { s.format("%a %-d %b").to_string() } else { String::new() };
        last_day = Some(day);
        let _ = write!(
            rows,
            "<tr><td class=d>{}</td><td class=m>{} – {}</td><td>{}</td><td class=n>{}</td><td class=r>{}</td><td class=r>{}</td></tr>",
            date_cell,
            timefmt::clock(s.time(), h24),
            e.end.map(|x| timefmt::clock(model::to_local(x).time(), h24)).unwrap_or_else(|| "now".into()),
            esc(&p.map(|p| p.name.clone()).unwrap_or_default()),
            esc(&e.note),
            timefmt::hm(secs),
            match p {
                Some(p) if amt > 0.0 => esc(&timefmt::money(amt, d.currency_of(p))),
                _ => String::new(),
            }
        );
    }

    let mut by: Vec<_> = st.by_project.iter().collect();
    by.sort_by_key(|x| std::cmp::Reverse(*x.1));
    let mut summary = String::new();
    for (id, secs) in by {
        let p = d.project(id);
        let amt = p.map(|p| *secs as f64 / 3600.0 * p.rate).unwrap_or(0.0);
        let _ = write!(
            summary,
            "<tr><td>{}</td><td class=n>{}</td><td class=r>{}</td><td class=r>{}</td></tr>",
            esc(&p.map(|p| p.name.clone()).unwrap_or_else(|| "No project".into())),
            esc(&p.map(|p| p.client.clone()).unwrap_or_default()),
            timefmt::hm(*secs),
            match p {
                Some(p) if amt > 0.0 => esc(&timefmt::money(amt, d.currency_of(p))),
                _ => String::new(),
            }
        );
    }
    // One figure per currency; amounts in different currencies never add up.
    let total_txt = st
        .money
        .iter()
        .filter(|(_, m)| m.open + m.paid > 0.0)
        .map(|(c, m)| timefmt::money(m.open + m.paid, c))
        .collect::<Vec<_>>()
        .join(" + ");

    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>Timesheet {title}</title>
<style>
*{{box-sizing:border-box}}body{{font:13px/1.45 system-ui,-apple-system,"Segoe UI",sans-serif;color:#16171a;margin:40px auto;max-width:900px;padding:0 24px}}
h1{{font-size:22px;margin:0}}.sub{{color:#6b6f76;margin:2px 0 24px}}
.fig{{display:flex;gap:40px;margin-bottom:28px}}.fig div span{{display:block;color:#6b6f76;font-size:12px}}.fig b{{font:600 20px ui-monospace,monospace}}
h2{{font-size:11px;letter-spacing:.08em;text-transform:uppercase;color:#8b8f96;margin:28px 0 8px}}
table{{width:100%;border-collapse:collapse}}td{{padding:7px 8px;border-bottom:1px solid #ebebe7;vertical-align:top}}
.r{{text-align:right;font-family:ui-monospace,monospace;white-space:nowrap}}.m{{font-family:ui-monospace,monospace;color:#6b6f76;white-space:nowrap}}
.d{{white-space:nowrap;font-weight:600}}.n{{color:#55585e}}tfoot td{{font-weight:600;border-bottom:0}}
@media print{{body{{margin:0}}button{{display:none}}}}button{{float:right;font:inherit;padding:6px 14px;border:1px solid #ccc;border-radius:8px;background:#fff;cursor:pointer}}
</style></head><body>
<button onclick="print()">Print / Save PDF</button>
<h1>Timesheet</h1><p class=sub>{title}</p>
<div class=fig><div><span>Worked</span><b>{worked}</b></div>{amount}</div>
<h2>By project</h2><table>{summary}<tfoot><tr><td>Total</td><td></td><td class=r>{worked}</td><td class=r>{total}</td></tr></tfoot></table>
<h2>Entries</h2><table>{rows}</table>
</body></html>"#,
        title = esc(title),
        worked = timefmt::hm(st.work),
        amount = if total_txt.is_empty() { String::new() } else { format!("<div><span>Amount</span><b>{}</b></div>", esc(&total_txt)) },
        total = esc(&total_txt),
    )
}
