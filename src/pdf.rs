//! A small PDF writer: A4 pages, two embedded fonts (full Unicode through
//! glyph ids, with a ToUnicode map so text can be copied and searched),
//! filled rectangles, lines and one optional image. Enough for invoices,
//! without a PDF library.

use flate2::{Compression, write::ZlibEncoder};
use skrifa::{FontRef, GlyphId, MetadataProvider, instance::{LocationRef, Size}};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;

pub const W: f32 = 595.28;
pub const H: f32 = 841.89;

pub const REGULAR: &[u8] = include_bytes!("../assets/fonts/Geist-Regular.ttf");
pub const BOLD: &[u8] = include_bytes!("../assets/fonts/Geist-SemiBold.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Regular,
    Bold,
}

struct FontState {
    data: &'static [u8],
    upem: f32,
    /// glyph id -> (advance in 1/1000 em, the char it came from)
    used: BTreeMap<u16, (f32, char)>,
}

impl FontState {
    fn new(data: &'static [u8]) -> Self {
        let upem = FontRef::new(data).map(|f| f.metrics(Size::unscaled(), LocationRef::default()).units_per_em as f32).unwrap_or(1000.0);
        Self { data, upem, used: BTreeMap::new() }
    }

    /// Glyph id, advance, and the character the glyph really shows:
    /// characters the font lacks print (and copy) as '?'.
    fn glyph(&self, c: char) -> (u16, f32, char) {
        let Ok(f) = FontRef::new(self.data) else { return (0, 500.0, '?') };
        let cm = f.charmap();
        let (gid, shown) = match cm.map(c) {
            Some(g) => (g, c),
            None => (cm.map('?').unwrap_or(GlyphId::NOTDEF), '?'),
        };
        let adv = f.glyph_metrics(Size::unscaled(), LocationRef::default()).advance_width(gid).unwrap_or(self.upem / 2.0);
        (u16::try_from(gid.to_u32()).unwrap_or(0), adv * 1000.0 / self.upem, shown)
    }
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
    fonts: [FontState; 2],
    pages: Vec<String>,
    image: Option<Image>,
}

fn esc_color(c: [f32; 3]) -> String {
    format!("{:.3} {:.3} {:.3}", c[0], c[1], c[2])
}

impl Doc {
    pub fn new() -> Self {
        Self { fonts: [FontState::new(REGULAR), FontState::new(BOLD)], pages: Vec::new(), image: None }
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

    fn fs(&self, f: Face) -> &FontState {
        &self.fonts[f as usize]
    }

    /// Text width in points.
    pub fn width(&self, text: &str, f: Face, size: f32) -> f32 {
        let fs = self.fs(f);
        text.chars().filter(|c| !c.is_control()).map(|c| fs.glyph(c).1).sum::<f32>() * size / 1000.0
    }

    /// Draws text with its baseline at `y` (top-down coordinates).
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, page: usize, x: f32, y: f32, text: &str, f: Face, size: f32, color: [f32; 3]) {
        if text.is_empty() {
            return;
        }
        let mut hex = String::new();
        let fs = &mut self.fonts[f as usize];
        for c in text.chars().filter(|c| !c.is_control()) {
            let (gid, adv, shown) = fs.glyph(c);
            fs.used.entry(gid).or_insert((adv, shown));
            let _ = write!(hex, "{gid:04X}");
        }
        let name = if f == Face::Regular { "F1" } else { "F2" };
        let _ = writeln!(self.pages[page], "BT {} rg /{name} {size:.2} Tf {x:.2} {:.2} Td <{hex}> Tj ET", esc_color(color), H - y);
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
        let mut out = Vec::new();
        for para in text.lines() {
            let mut line = String::new();
            for word in para.split(' ') {
                let cand = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
                if self.width(&cand, f, size) <= max || line.is_empty() {
                    line = cand;
                    // A single word wider than the line: cut it by characters.
                    while self.width(&line, f, size) > max && line.chars().count() > 1 {
                        let mut cut = String::new();
                        for c in line.chars() {
                            if self.width(&format!("{cut}{c}"), f, size) > max {
                                break;
                            }
                            cut.push(c);
                        }
                        let rest: String = line.chars().skip(cut.chars().count().max(1)).collect();
                        out.push(if cut.is_empty() { line.chars().take(1).collect() } else { cut });
                        line = rest;
                    }
                } else {
                    out.push(std::mem::take(&mut line));
                    line = word.to_owned();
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

        let font_ids: Vec<usize> = self
            .fonts
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let file = add(stream(&format!("/Length1 {}", f.data.len()), f.data));
                let base = if i == 0 { "Geist-Regular" } else { "Geist-SemiBold" };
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
                    for (gid, (_, c)) in chunk {
                        let mut u = [0u16; 2];
                        let units: String = c.encode_utf16(&mut u).iter().map(|x| format!("{x:04X}")).collect();
                        let _ = writeln!(cmap, "<{gid:04X}> <{units}>");
                    }
                    let _ = writeln!(cmap, "endbfchar");
                }
                cmap.push_str("endcmap CMapName currentdict /CMap defineresource pop end end");
                let tu = add(stream("", cmap.as_bytes()));
                add(
                    format!(
                        "<< /Type /Font /Subtype /Type0 /BaseFont /{base} /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {tu} 0 R >>"
                    )
                    .into_bytes(),
                )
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
            "<< /Font << /F1 {} 0 R /F2 {} 0 R >>{} >>",
            font_ids[0],
            font_ids[1],
            image_id.map(|i| format!(" /XObject << /Im1 {i} 0 R >>")).unwrap_or_default()
        );
        let mut kids = Vec::new();
        for content in &self.pages {
            let c = add(stream("", content.as_bytes()));
            kids.push(add(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] /Resources {res} /Contents {c} 0 R >>").into_bytes()));
        }
        let title_hex: String = std::iter::once(0xFEFFu16).chain(title.encode_utf16()).map(|u| format!("{u:04X}")).collect();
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
        d.text(p, 10.0, 10.0, "ක?", Face::Regular, 10.0, [0.0; 3]);
        // One glyph ('?') used for both, mapped back to '?'.
        assert_eq!(d.fonts[0].used.len(), 1);
        assert_eq!(d.fonts[0].used.values().next().unwrap().1, '?');
    }
}
