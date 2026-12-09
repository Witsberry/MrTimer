//! A small PDF writer: A4 pages, two embedded fonts (full Unicode through
//! glyph ids, with a ToUnicode map so text can be copied and searched),
//! filled rectangles, lines and one optional image. Enough for invoices,
//! without a PDF library.

use flate2::{Compression, write::ZlibEncoder};
use skrifa::{FontRef, GlyphId, MetadataProvider, instance::{LocationRef, Size}};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;

pub const W: f32 = 595.28;
pub const H: f32 = 841.89;

/// Plus Jakarta Sans, shared with the app's own text (theme.rs).
pub const REGULAR: &[u8] = include_bytes!("../assets/fonts/PlusJakartaSans-Regular.ttf");
pub const BOLD: &[u8] = include_bytes!("../assets/fonts/PlusJakartaSans-SemiBold.ttf");
/// Scripts Jakarta lacks. Used on screen too (theme.rs) and embedded in a PDF
/// only when the text needs them.
pub const SINHALA: &[u8] = include_bytes!("../assets/fonts/NotoSansSinhala-Regular.ttf");
pub const TAMIL: &[u8] = include_bytes!("../assets/fonts/NotoSansTamil-Regular.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Regular,
    Bold,
}

/// Font slots: 0 Jakarta Regular, 1 Jakarta SemiBold, then the fallbacks.
const FALLBACKS: [usize; 2] = [2, 3];

struct FontState {
    data: &'static [u8],
    name: &'static str,
    upem: f32,
    shaper: Option<harfrust::Font>,
    /// glyph id -> (advance in 1/1000 em, the text it stands for)
    used: BTreeMap<u16, (f32, String)>,
    /// char -> (glyph id, advance, shown char, present in the font)
    cache: RefCell<HashMap<char, (u16, f32, char, bool)>>,
}

impl FontState {
    fn new(data: &'static [u8], name: &'static str) -> Self {
        let upem = FontRef::new(data).map(|f| f.metrics(Size::unscaled(), LocationRef::default()).units_per_em as f32).unwrap_or(1000.0);
        Self { data, name, upem, shaper: harfrust::Font::new(data, 0), used: BTreeMap::new(), cache: RefCell::new(HashMap::new()) }
    }

    fn has(&self, c: char) -> bool {
        self.lookup(c).3
    }

    /// Advance of a glyph in font units.
    fn advance(&self, gid: u32) -> f32 {
        FontRef::new(self.data)
            .ok()
            .and_then(|f| f.glyph_metrics(Size::unscaled(), LocationRef::default()).advance_width(GlyphId::new(gid)))
            .unwrap_or(self.upem / 2.0)
    }

    /// Glyph id, advance, and the character the glyph really shows:
    /// characters the font lacks print (and copy) as '?'.
    fn glyph(&self, c: char) -> (u16, f32, char) {
        let (g, a, s, _) = self.lookup(c);
        (g, a, s)
    }

    fn lookup(&self, c: char) -> (u16, f32, char, bool) {
        if let Some(v) = self.cache.borrow().get(&c) {
            return *v;
        }
        let v = self.lookup_uncached(c);
        self.cache.borrow_mut().insert(c, v);
        v
    }

    fn lookup_uncached(&self, c: char) -> (u16, f32, char, bool) {
        let Ok(f) = FontRef::new(self.data) else { return (0, 500.0, '?', false) };
        let cm = f.charmap();
        let (gid, shown) = match cm.map(c) {
            Some(g) => (g, c),
            None => (cm.map('?').unwrap_or(GlyphId::NOTDEF), '?'),
        };
        let adv = f.glyph_metrics(Size::unscaled(), LocationRef::default()).advance_width(gid).unwrap_or(self.upem / 2.0);
        (u16::try_from(gid.to_u32()).unwrap_or(0), adv * 1000.0 / self.upem, shown, shown == c)
    }

    /// Shapes a run: (glyph id, x advance, x offset, y offset, cluster
    /// start byte) in font units.
    fn shape(&self, run: &str) -> Vec<(u32, f32, f32, f32, usize)> {
        let Some(font) = &self.shaper else { return Vec::new() };
        let mut buf = harfrust::Buffer::new();
        buf.push_str(run);
        buf.guess_segment_properties();
        let sf = harfrust::ShaperFont::new(font);
        if harfrust::shape(&sf, &mut buf, harfrust::ShapeOptions::new()).is_err() {
            return Vec::new();
        }
        buf.glyph_infos()
            .iter()
            .zip(buf.glyph_positions())
            .map(|(i, p)| (i.glyph_id, p.x_advance as f32, p.x_offset as f32, p.y_offset as f32, i.cluster as usize))
            .collect()
    }
}

/// Splits text into runs of one font. Jakarta (the face's own font) is
/// preferred; a fallback takes characters Jakarta lacks, and keeps the
/// marks, joiners and spaces that follow so clusters stay whole.
fn runs<'a>(fonts: &[FontState], text: &'a str, primary: usize) -> Vec<(usize, &'a str)> {
    let mut out: Vec<(usize, &'a str)> = Vec::new();
    let mut start = 0;
    let mut cur: Option<usize> = None;
    for (i, c) in text.char_indices() {
        let pick = if cur.is_some_and(|f| f != primary && fonts[f].has(c)) {
            cur.unwrap_or(primary)
        } else if fonts[primary].has(c) {
            primary
        } else {
            FALLBACKS.into_iter().find(|f| fonts[*f].has(c)).unwrap_or(primary)
        };
        if cur != Some(pick) {
            if let Some(f) = cur {
                out.push((f, &text[start..i]));
            }
            start = i;
            cur = Some(pick);
        }
    }
    if let Some(f) = cur {
        out.push((f, &text[start..]));
    }
    out
}

/// A text string as a PDF UTF-16BE hex string.
fn utf16_hex(s: &str) -> String {
    std::iter::once(0xFEFFu16).chain(s.encode_utf16()).map(|u| format!("{u:04X}")).collect()
}

/// Larger logos are refused: they would bloat every invoice and cost a lot
/// of memory to decode.
pub const MAX_IMAGE_SIDE: u32 = 4096;

/// An image ready for embedding.
pub struct Image {
    pub w: u32,
    pub h: u32,
    /// (filter, colour space, bits, data, optional alpha mask as gray)
    kind: ImageData,
}

enum ImageData {
    Jpeg { data: Vec<u8>, gray: bool },
    Raw { rgb: Vec<u8>, alpha: Option<Vec<u8>> },
}

impl Image {
    /// PNG or JPEG bytes. `None` if the file is neither or is damaged.
    pub fn from_bytes(b: &[u8]) -> Option<Image> {
        if b.starts_with(&[0xFF, 0xD8]) {
            let (w, h, comps) = jpeg_info(b)?;
            if comps != 1 && comps != 3 {
                return None; // CMYK JPEGs print with inverted colours; refuse.
            }
            if w == 0 || h == 0 || w > MAX_IMAGE_SIDE || h > MAX_IMAGE_SIDE {
                return None;
            }
            return Some(Image { w, h, kind: ImageData::Jpeg { data: b.to_vec(), gray: comps == 1 } });
        }
        let mut dec = png::Decoder::new(std::io::Cursor::new(b));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = dec.read_info().ok()?;
        let (w, h) = (r.info().width, r.info().height);
        if w == 0 || h == 0 || w > MAX_IMAGE_SIDE || h > MAX_IMAGE_SIDE {
            return None;
        }
        let mut buf = vec![0; r.output_buffer_size()?];
        let info = r.next_frame(&mut buf).ok()?;
        let px = &buf[..info.buffer_size()];
        let (mut rgb, mut alpha) = (Vec::new(), Vec::new());
        match info.color_type {
            png::ColorType::Rgb => rgb = px.to_vec(),
            png::ColorType::Rgba => px.as_chunks::<4>().0.iter().for_each(|p| {
                rgb.extend_from_slice(&p[..3]);
                alpha.push(p[3]);
            }),
            png::ColorType::Grayscale => px.iter().for_each(|g| rgb.extend_from_slice(&[*g, *g, *g])),
            png::ColorType::GrayscaleAlpha => px.as_chunks::<2>().0.iter().for_each(|p| {
                rgb.extend_from_slice(&[p[0], p[0], p[0]]);
                alpha.push(p[1]);
            }),
            png::ColorType::Indexed => return None, // EXPAND turns these into RGB(A)
        }
        if rgb.len() != w as usize * h as usize * 3 {
            return None;
        }
        let alpha = (!alpha.is_empty() && alpha.iter().any(|a| *a < 255)).then_some(alpha);
        Some(Image { w: info.width, h: info.height, kind: ImageData::Raw { rgb, alpha } })
    }
}

/// Width, height and component count from a JPEG's frame header.
fn jpeg_info(b: &[u8]) -> Option<(u32, u32, u8)> {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let m = b[i + 1];
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if matches!(m, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
            let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32;
            return Some((w, h, b[i + 9]));
        }
        i += 2 + len;
    }
    None
}

pub struct Doc {
    fonts: Vec<FontState>,
    pages: Vec<String>,
    image: Option<Image>,
}

fn esc_color(c: [f32; 3]) -> String {
    format!("{:.3} {:.3} {:.3}", c[0], c[1], c[2])
}

impl Doc {
    pub fn new() -> Self {
        Self {
            fonts: vec![
                FontState::new(REGULAR, "PlusJakartaSans-Regular"),
                FontState::new(BOLD, "PlusJakartaSans-SemiBold"),
                FontState::new(SINHALA, "NotoSansSinhala-Regular"),
                FontState::new(TAMIL, "NotoSansTamil-Regular"),
            ],
            pages: Vec::new(),
            image: None,
        }
    }

    pub fn set_image(&mut self, img: Image) {
        self.image = Some(img);
    }

    pub fn add_page(&mut self) -> usize {
        self.pages.push(String::new());
        self.pages.len() - 1
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Text width in points.
    pub fn width(&self, text: &str, f: Face, size: f32) -> f32 {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        runs(&self.fonts, &clean, f as usize)
            .into_iter()
            .map(|(fi, run)| {
                let fs = &self.fonts[fi];
                if fi < 2 {
                    run.chars().map(|c| fs.glyph(c).1).sum::<f32>() / 1000.0
                } else {
                    fs.shape(run).iter().map(|g| g.1).sum::<f32>() / fs.upem
                }
            })
            .sum::<f32>()
            * size
    }

    /// Draws text with its baseline at `y` (top-down coordinates).
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, page: usize, x: f32, y: f32, text: &str, f: Face, size: f32, color: [f32; 3]) {
        if text.is_empty() {
            return;
        }
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        let mut out = String::new();
        let mut pen = x;
        for (fi, run) in runs(&self.fonts, &clean, f as usize) {
            let fs = &mut self.fonts[fi];
            if fi < 2 {
                // Jakarta: one glyph per character, widths from the font.
                let mut hex = String::new();
                let mut w = 0.0;
                for c in run.chars() {
                    let (gid, adv, shown) = fs.glyph(c);
                    fs.used.entry(gid).or_insert((adv, shown.to_string()));
                    let _ = write!(hex, "{gid:04X}");
                    w += adv;
                }
                let _ = writeln!(out, "/F{} {size:.2} Tf 0 Tr 1 0 0 1 {pen:.2} {:.2} Tm <{hex}> Tj", fi + 1, H - y);
                pen += w * size / 1000.0;
                continue;
            }
            // Fallback script: shaped, each glyph placed where the shaper
            // put it. The run carries its text as ActualText, so copying
            // gives the characters typed, not the glyph order.
            let glyphs = fs.shape(run);
            let scale = size / fs.upem;
            let _ = write!(out, "/Span << /ActualText <{}> >> BDC /F{} {size:.2} Tf ", utf16_hex(run), fi + 1);
            // No bold cut of these fonts: thicken the outline instead.
            if f == Face::Bold {
                let _ = write!(out, "{} RG 2 Tr {:.3} w ", esc_color(color), size * 0.035);
            } else {
                out.push_str("0 Tr ");
            }
            let mut hex = String::new();
            let mut next: Option<(f32, f32)> = None;
            let mut x_units = 0.0;
            for (k, (gid, xa, xo, yo, cl)) in glyphs.iter().enumerate() {
                let gid16 = u16::try_from(*gid).unwrap_or(0);
                let adv = fs.advance(*gid);
                // The first glyph of a cluster stands for its text.
                let end = glyphs.iter().skip(k + 1).map(|g| g.4).find(|c| c != cl).unwrap_or(run.len());
                let first = k == 0 || glyphs[k - 1].4 != *cl;
                let txt = if first { run.get(*cl..end.max(*cl)).unwrap_or("").to_owned() } else { String::new() };
                let e = fs.used.entry(gid16).or_insert((adv * 1000.0 / fs.upem, String::new()));
                if e.1.is_empty() && !txt.is_empty() && txt.chars().count() == 1 {
                    e.1 = txt;
                }
                let gx = pen + (x_units + xo) * scale;
                let gy = H - y + yo * scale;
                if next.is_some_and(|(nx, ny)| (nx - gx).abs() < 0.005 && (ny - gy).abs() < 0.005) {
                    let _ = write!(hex, "{gid16:04X}");
                } else {
                    if !hex.is_empty() {
                        let _ = write!(out, "<{hex}> Tj ");
                        hex.clear();
                    }
                    let _ = write!(out, "1 0 0 1 {gx:.3} {gy:.3} Tm ");
                    let _ = write!(hex, "{gid16:04X}");
                }
                next = Some((gx + adv * scale, gy));
                x_units += xa;
            }
            if !hex.is_empty() {
                let _ = write!(out, "<{hex}> Tj ");
            }
            out.push_str("EMC
");
            pen += x_units * scale;
        }
        let _ = writeln!(self.pages[page], "BT {} rg {out}ET", esc_color(color));
    }

    /// Right-aligned text ending at `x`.
    #[allow(clippy::too_many_arguments)]
    pub fn text_right(&mut self, page: usize, x: f32, y: f32, text: &str, f: Face, size: f32, color: [f32; 3]) {
        let w = self.width(text, f, size);
        self.text(page, x - w, y, text, f, size, color);
    }

    /// Filled rectangle; `y` is the top edge.
    pub fn rect(&mut self, page: usize, x: f32, y: f32, w: f32, h: f32, color: [f32; 3]) {
        let _ = writeln!(self.pages[page], "{} rg {x:.2} {:.2} {w:.2} {h:.2} re f", esc_color(color), H - y - h);
    }

    pub fn hline(&mut self, page: usize, x1: f32, x2: f32, y: f32, width: f32, color: [f32; 3]) {
        let _ = writeln!(self.pages[page], "{} RG {width:.2} w {x1:.2} {:.2} m {x2:.2} {:.2} l S", esc_color(color), H - y, H - y);
    }

    /// Draws the document's image inside the box, keeping its aspect.
    /// Returns the drawn (width, height).
    pub fn image(&mut self, page: usize, x: f32, y: f32, max_w: f32, max_h: f32) -> (f32, f32) {
        let Some(img) = &self.image else { return (0.0, 0.0) };
        let s = (max_w / img.w as f32).min(max_h / img.h as f32);
        let (w, h) = (img.w as f32 * s, img.h as f32 * s);
        let _ = writeln!(self.pages[page], "q {w:.2} 0 0 {h:.2} {x:.2} {:.2} cm /Im1 Do Q", H - y - h);
        (w, h)
    }

    /// Breaks text into lines no wider than `max` points (keeps line breaks).
    pub fn wrap(&self, text: &str, f: Face, size: f32, max: f32) -> Vec<String> {
        let space = self.width(" ", f, size);
        let mut out = Vec::new();
        for para in text.lines() {
            let mut line = String::new();
            let mut lw = 0.0;
            for word in para.split(' ') {
                let ww = self.width(word, f, size);
                if line.is_empty() {
                    (line, lw) = (word.to_owned(), ww);
                } else if lw + space + ww <= max {
                    line.push(' ');
                    line.push_str(word);
                    lw += space + ww;
                } else {
                    out.push(std::mem::take(&mut line));
                    (line, lw) = (word.to_owned(), ww);
                }
                // A single word wider than the line: cut it by characters.
                while lw > max && line.chars().count() > 1 {
                    let (mut cut, mut cw) = (String::new(), 0.0);
                    for c in line.chars() {
                        let w = self.width(c.encode_utf8(&mut [0; 4]), f, size);
                        if cw + w > max && !cut.is_empty() {
                            break;
                        }
                        cut.push(c);
                        cw += w;
                    }
                    line = line[cut.len()..].to_owned();
                    out.push(cut);
                    lw = self.width(&line, f, size);
                    if line.is_empty() {
                        break;
                    }
                }
            }
            out.push(line);
        }
        out
    }

    /// The finished file.
    pub fn finish(self, title: &str) -> Vec<u8> {
        let mut objs: Vec<Vec<u8>> = Vec::new();
        // Reserve: 1 catalog, 2 pages tree. Fill later.
        objs.push(Vec::new());
        objs.push(Vec::new());
        let mut add = |o: Vec<u8>| {
            objs.push(o);
            objs.len()
        };

        let font_ids: Vec<(usize, usize)> = self
            .fonts
            .iter()
            .enumerate()
            .filter(|(i, f)| *i < 2 || !f.used.is_empty())
            .map(|(i, f)| {
                let file = add(stream(&format!("/Length1 {}", f.data.len()), f.data));
                let base = f.name;
                let desc = add(
                    format!(
                        "<< /Type /FontDescriptor /FontName /{base} /Flags 32 /FontBBox [-200 -300 1200 1000] /ItalicAngle 0 \
                         /Ascent 900 /Descent -250 /CapHeight 700 /StemV 80 /FontFile2 {file} 0 R >>"
                    )
                    .into_bytes(),
                );
                let mut widths = String::new();
                for (gid, (adv, _)) in &f.used {
                    let _ = write!(widths, "{gid} [{adv:.0}] ");
                }
                let cid = add(
                    format!(
                        "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{base} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
                         /FontDescriptor {desc} 0 R /CIDToGIDMap /Identity /DW 500 /W [{widths}] >>"
                    )
                    .into_bytes(),
                );
                let mut cmap = String::from(
                    "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def \
                     /CMapName /Adobe-Identity-UCS def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
                );
                let used: Vec<_> = f.used.iter().collect();
                for chunk in used.chunks(100) {
                    let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
                    for (gid, (_, t)) in chunk {
                        // Glyphs without their own text (parts of a
                        // cluster) map to nothing; ActualText covers them.
                        let units: String = if t.is_empty() { "200B".into() } else { t.encode_utf16().map(|x| format!("{x:04X}")).collect() };
                        let _ = writeln!(cmap, "<{gid:04X}> <{units}>");
                    }
                    let _ = writeln!(cmap, "endbfchar");
                }
                cmap.push_str("endcmap CMapName currentdict /CMap defineresource pop end end");
                let tu = add(stream("", cmap.as_bytes()));
                let id = add(
                    format!(
                        "<< /Type /Font /Subtype /Type0 /BaseFont /{base} /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {tu} 0 R >>"
                    )
                    .into_bytes(),
                );
                (i, id)
            })
            .collect();

        let image_id = self.image.as_ref().map(|img| match &img.kind {
            ImageData::Jpeg { data, gray } => {
                let cs = if *gray { "DeviceGray" } else { "DeviceRGB" };
                let mut o = format!(
                    "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /{cs} /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
                    img.w,
                    img.h,
                    data.len()
                )
                .into_bytes();
                o.extend_from_slice(data);
                o.extend_from_slice(b"\nendstream");
                add(o)
            }
            ImageData::Raw { rgb, alpha } => {
                let smask = alpha.as_ref().map(|a| {
                    add(stream(&format!("/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8", img.w, img.h), a))
                });
                let sm = smask.map(|s| format!(" /SMask {s} 0 R")).unwrap_or_default();
                add(stream(
                    &format!("/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8{sm}", img.w, img.h),
                    rgb,
                ))
            }
        });

        let res = format!(
            "<< /Font << {}>>{} >>",
            font_ids.iter().map(|(i, id)| format!("/F{} {id} 0 R ", i + 1)).collect::<String>(),
            image_id.map(|i| format!(" /XObject << /Im1 {i} 0 R >>")).unwrap_or_default()
        );
        let mut kids = Vec::new();
        for content in &self.pages {
            let c = add(stream("", content.as_bytes()));
            kids.push(add(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] /Resources {res} /Contents {c} 0 R >>").into_bytes()));
        }
        let title_hex = utf16_hex(title);
        let info = add(format!("<< /Title <{title_hex}> /Producer (Mr.Timer) /Creator (Mr.Timer) >>").into_bytes());
        objs[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
        objs[1] = format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.iter().map(|k| format!("{k} 0 R")).collect::<Vec<_>>().join(" "),
            kids.len()
        )
        .into_bytes();

        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(o);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let mut x = format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1);
        for o in offsets {
            let _ = writeln!(x, "{o:010} 00000 n ");
        }
        let _ = write!(x, "trailer\n<< /Size {} /Root 1 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1);
        out.extend_from_slice(x.as_bytes());
        out
    }
}

/// A Flate-compressed stream object with extra dictionary entries.
fn stream(extra: &str, data: &[u8]) -> Vec<u8> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
    let _ = z.write_all(data);
    let body = z.finish().unwrap_or_default();
    let mut o = format!("<< {extra} /Filter /FlateDecode /Length {} >>\nstream\n", body.len()).into_bytes();
    o.extend_from_slice(&body);
    o.extend_from_slice(b"\nendstream");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_valid_looking_pdf() {
        let mut d = Doc::new();
        let p = d.add_page();
        d.text(p, 50.0, 80.0, "Invoice € 1,234.50 — Zoë", Face::Bold, 20.0, [0.0, 0.0, 0.0]);
        d.rect(p, 50.0, 100.0, 200.0, 20.0, [0.9, 0.9, 0.9]);
        assert!(d.width("Hello", Face::Regular, 10.0) > 10.0);
        let lines = d.wrap("one two three four five six seven", Face::Regular, 10.0, 60.0);
        assert!(lines.len() > 1);
        let pdf = d.finish("Test");
        assert!(pdf.starts_with(b"%PDF-1.7"));
        assert!(pdf.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn reads_jpeg_size() {
        // Minimal SOF0 header after SOI.
        let b = [0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 0, 40, 0, 80, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(jpeg_info(&b), Some((80, 40, 3)));
    }

    #[test]
    fn refuses_bad_images() {
        // JPEG with zero size, CMYK, truncated data, garbage.
        let zero = [0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(Image::from_bytes(&zero).is_none());
        let cmyk = [0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 0, 40, 0, 80, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(Image::from_bytes(&cmyk).is_none());
        assert!(Image::from_bytes(&[0xFF, 0xD8, 0xFF]).is_none());
        assert!(Image::from_bytes(b"\x89PNG\r\n\x1a\nbroken").is_none());
        assert!(Image::from_bytes(&[]).is_none());
    }

    #[test]
    fn missing_glyphs_copy_as_question_marks() {
        let mut d = Doc::new();
        let p = d.add_page();
        d.text(p, 10.0, 10.0, "你?", Face::Regular, 10.0, [0.0; 3]);
        // One glyph ('?') used for both, mapped back to '?'.
        assert_eq!(d.fonts[0].used.len(), 1);
        assert_eq!(d.fonts[0].used.values().next().unwrap().1, "?");
    }

    #[test]
    fn sinhala_and_tamil_use_their_fonts() {
        let mut d = Doc::new();
        let p = d.add_page();
        let text = "ශ්‍රී ලංකා Ltd · தமிழ் நாடு";
        let r = runs(&d.fonts, text, 0);
        assert_eq!(r.iter().map(|x| x.0).collect::<Vec<_>>(), vec![2, 0, 3]);
        assert!(d.width(text, Face::Regular, 10.0) > 50.0);
        d.text(p, 10.0, 20.0, text, Face::Bold, 12.0, [0.0; 3]);
        // Shaping replaced characters with real glyphs, not '?'.
        let q = d.fonts[2].glyph('?').0;
        assert!(!d.fonts[2].used.is_empty() && !d.fonts[2].used.contains_key(&q));
        assert!(!d.fonts[3].used.is_empty());
        let pdf = d.finish("ශ්‍රී");
        assert!(pdf.windows(23).any(|w| w == b"NotoSansSinhala-Regular"));
        if let Ok(out) = std::env::var("MRTIMER_PDF_OUT") {
            std::fs::write(out, &pdf).unwrap();
        }
    }
}
