//! Bounded image-only PDF. The caller publishes the finished temporary file.
use flate2::{write::ZlibEncoder, Compression};
use image::{imageops::FilterType, RgbImage};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Seek, Write};
use std::path::Path;

const TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_SLIDES: usize = 10_000;

/// Returns the PDF `/ColorSpace` name if `bytes` is a standard 8-bit baseline
/// JPEG that PDF readers can decode directly with `/Filter /DCTDecode`.
fn passthrough_jpeg_colorspace(
    bytes: &[u8],
    expected_w: u32,
    expected_h: u32,
) -> Option<&'static str> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    let mut sof_cs = None;
    while i + 2 <= bytes.len() {
        while i < bytes.len() && bytes[i] != 0xFF {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            return None;
        }
        let seg_len = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
        if seg_len < 2 || i + seg_len > bytes.len() {
            return None;
        }
        let body = &bytes[i + 2..i + seg_len];
        if marker == 0xEE && body.starts_with(b"Adobe") {
            // Avoid Adobe APP14 color-transform ambiguity; fall back to FlateDecode.
            return None;
        }
        if marker == 0xC0 {
            if body.len() < 6 {
                return None;
            }
            let precision = body[0];
            let height = u32::from(u16::from_be_bytes([body[1], body[2]]));
            let width = u32::from(u16::from_be_bytes([body[3], body[4]]));
            let components = body[5];
            if precision != 8 || width != expected_w || height != expected_h {
                return None;
            }
            sof_cs = match components {
                1 => Some("/DeviceGray"),
                3 => Some("/DeviceRGB"),
                _ => return None,
            };
        } else if (0xC1..=0xCF).contains(&marker)
            && marker != 0xC4
            && marker != 0xC8
            && marker != 0xCC
        {
            // Progressive, arithmetic, lossless, or hierarchical JPEG -> fall back to FlateDecode.
            return None;
        }
        i += seg_len;
    }
    sof_cs
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("PPT 导出超过图片数量或数据大小限制")]
    Limit,
    #[error("PPT 图片无效，或导出尚无有效页面")]
    Image,
    #[error("无法写入完整的 PPT PDF")]
    Io(#[from] std::io::Error),
}

struct Fingerprint {
    exact: [u8; 32],
    edges: [u16; 16],
    ratio: f64,
    preview: RgbImage,
}
impl Fingerprint {
    fn new(rgb: &RgbImage) -> Self {
        let preview = image::imageops::resize(rgb, 640, 360, FilterType::Triangle);
        let small = image::imageops::resize(
            &image::imageops::grayscale(&preview),
            17,
            16,
            FilterType::Triangle,
        );
        let edges = std::array::from_fn(|y| {
            (0..16).fold(0, |bits, x| {
                bits << 1
                    | u16::from(
                        small.get_pixel(x, y as u32)[0] > small.get_pixel(x + 1, y as u32)[0],
                    )
            })
        });
        let mut digest = Sha256::new();
        digest.update(rgb.width().to_be_bytes());
        digest.update(rgb.height().to_be_bytes());
        digest.update(rgb.as_raw());
        Self {
            exact: digest.finalize().into(),
            edges,
            ratio: f64::from(rgb.width()) / f64::from(rgb.height()),
            preview,
        }
    }

    fn same(&self, other: &Self) -> bool {
        if self.exact == other.exact {
            return true;
        }
        if (self.ratio - other.ratio).abs() > 0.005
            || self
                .edges
                .iter()
                .zip(other.edges)
                .map(|(a, b)| (a ^ b).count_ones())
                .sum::<u32>()
                > 12
        {
            return false;
        }
        let mut total = [0_u32; 3];
        let mut blocks = [0_u16; 40 * 23];
        let (mut left, mut top, mut right, mut bottom) = (640, 360, 0, 0);
        let mut strong = [0usize; 2];
        let mut changed = 0;
        for (i, (a, b)) in self
            .preview
            .pixels()
            .zip(other.preview.pixels())
            .enumerate()
        {
            let delta = std::array::from_fn::<_, 3, _>(|c| a[c].abs_diff(b[c]));
            for c in 0..3 {
                total[c] += u32::from(delta[c]);
            }
            let channel = (0..3).max_by_key(|&c| delta[c]).unwrap();
            let d = delta[channel];
            if d <= 32 {
                continue;
            }
            let (x, y) = (i % 640, i / 640);
            let block = &mut blocks[y / 16 * 40 + x / 16];
            *block += 1;
            changed += 1;
            if changed > 240 || *block > 144 {
                return false;
            }
            if d >= 80 {
                strong[usize::from(a[channel] > b[channel])] += 1;
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
        // A moving pointer both uncovers and covers pixels in a compact area.
        // A new pen stroke generally changes pixels in only one direction.
        let [a, b] = strong;
        if a + b >= 6 || blocks.into_iter().any(|n| n >= 12) || changed > 96 {
            let balanced = a.min(b) * 2 >= a.max(b) && a.min(b) >= 3;
            let pointer = right.saturating_sub(left) <= 20
                && bottom.saturating_sub(top) <= 20
                && a + b <= 110;
            let clock = left >= 564 && top >= 340 && a + b <= 90;
            if !balanced || !(pointer || clock) {
                return false;
            }
        }
        total.into_iter().all(|sum| sum <= 576_000)
    }
}

struct Page {
    fingerprint: Fingerprint,
    width: u32,
    height: u32,
    times: Vec<u64>,
}

pub struct SlidePdf {
    output: BufWriter<File>,
    offsets: Vec<u64>,
    pages: Vec<Page>,
    encoded: u64,
    decoded: u64,
    count: usize,
}
impl SlidePdf {
    pub fn create(path: &Path, snapshot: &str) -> Result<Self, Error> {
        if snapshot.len() != 64 || !snapshot.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Image);
        }
        let mut output =
            BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?);
        writeln!(output, "%PDF-1.4\n%BUAA-Slides {snapshot}")?;
        Ok(Self {
            output,
            offsets: vec![0; 4],
            pages: vec![],
            encoded: 0,
            decoded: 0,
            count: 0,
        })
    }

    fn object(&mut self, id: usize) -> Result<(), Error> {
        self.offsets.resize(self.offsets.len().max(id + 1), 0);
        self.offsets[id] = self.output.stream_position()?;
        writeln!(self.output, "{id} 0 obj")?;
        Ok(())
    }

    pub fn add(&mut self, bytes: &[u8], seconds: u64) -> Result<(), Error> {
        self.count += 1;
        self.encoded += bytes.len() as u64;
        if self.count > MAX_SLIDES || self.encoded > TOTAL_BYTES {
            return Err(Error::Limit);
        }
        let (image, mime, _original_bytes, was_oriented) =
            crate::slide_image::decode(bytes, true).map_err(|_| Error::Image)?;
        let rgb = image.into_rgb8();
        let fingerprint = Fingerprint::new(&rgb);
        if let Some(page) = self
            .pages
            .iter_mut()
            .find(|page| page.fingerprint.same(&fingerprint))
        {
            page.times.push(seconds);
            return Ok(());
        }
        self.decoded += fingerprint.preview.as_raw().len() as u64;
        if self.decoded > TOTAL_BYTES {
            return Err(Error::Limit);
        }
        let (width, height) = rgb.dimensions();
        let id = 4 + self.pages.len() * 4;
        self.object(id)?;
        if mime == "image/jpeg" && !was_oriented {
            if let Some(color_space) = passthrough_jpeg_colorspace(bytes, width, height) {
                writeln!(
                    self.output,
                    "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace {color_space} /BitsPerComponent 8 /Filter /DCTDecode /Length {} 0 R >>\nstream",
                    id + 1
                )?;
                let start = self.output.stream_position()?;
                self.output.write_all(bytes)?;
                let length = self.output.stream_position()? - start;
                writeln!(self.output, "\nendstream\nendobj")?;
                self.object(id + 1)?;
                writeln!(self.output, "{length}\nendobj")?;
                self.pages.push(Page {
                    fingerprint,
                    width,
                    height,
                    times: vec![seconds],
                });
                return Ok(());
            }
        }
        writeln!(self.output, "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} 0 R >>\nstream", id + 1)?;
        let start = self.output.stream_position()?;
        let mut encoder = ZlibEncoder::new(&mut self.output, Compression::fast());
        encoder.write_all(rgb.as_raw())?;
        encoder.finish()?;
        let length = self.output.stream_position()? - start;
        writeln!(self.output, "\nendstream\nendobj")?;
        self.object(id + 1)?;
        writeln!(self.output, "{length}\nendobj")?;
        self.pages.push(Page {
            fingerprint,
            width,
            height,
            times: vec![seconds],
        });
        Ok(())
    }

    pub fn finish(&mut self) -> Result<usize, Error> {
        let count = self.pages.len();
        if count == 0 {
            return Err(Error::Image);
        }
        for index in 0..count {
            let page = &self.pages[index];
            let height = 960.0 * f64::from(page.height) / f64::from(page.width);
            let clock = |seconds: u64| {
                format!(
                    "{:02}:{:02}:{:02}",
                    seconds / 3600,
                    seconds / 60 % 60,
                    seconds % 60
                )
            };
            let mut times = page
                .times
                .iter()
                .take(8)
                .map(|&time| clock(time))
                .collect::<Vec<_>>()
                .join(", ");
            if page.times.len() > 8 {
                times.push_str(&format!(" +{}", page.times.len() - 8));
            }
            let content = format!("q 960 0 0 {height:.4} 0 22 cm /Slide Do Q\nBT /F1 9 Tf 0.45 g 12 7 Td ({} / {count}    {times}) Tj ET\n", index + 1);
            let id = 4 + index * 4;
            self.object(id + 2)?;
            writeln!(self.output, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 960 {:.4}] /Resources << /XObject << /Slide {id} 0 R >> /Font << /F1 3 0 R >> >> /Contents {} 0 R >>\nendobj", height + 22.0, id + 3)?;
            self.object(id + 3)?;
            write!(
                self.output,
                "<< /Length {} >>\nstream\n{content}endstream\nendobj\n",
                content.len()
            )?;
        }
        self.object(1)?;
        writeln!(self.output, "<< /Type /Catalog /Pages 2 0 R >>\nendobj")?;
        self.object(2)?;
        let kids = (0..count)
            .map(|i| format!("{} 0 R", 6 + i * 4))
            .collect::<Vec<_>>()
            .join(" ");
        writeln!(
            self.output,
            "<< /Type /Pages /Kids [{kids}] /Count {count} >>\nendobj"
        )?;
        self.object(3)?;
        writeln!(
            self.output,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj"
        )?;
        let xref = self.output.stream_position()?;
        let size = self.offsets.len();
        writeln!(self.output, "xref\n0 {size}\n0000000000 65535 f ")?;
        for offset in &self.offsets[1..] {
            writeln!(self.output, "{offset:010} 00000 n ")?;
        }
        writeln!(
            self.output,
            "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
        )?;
        self.output.flush()?;
        self.output.get_ref().sync_all()?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    fn png(image: &RgbImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn merges_clock_change_and_light_jpeg_artifacts() {
        let mut base = RgbImage::from_pixel(640, 360, image::Rgb([240; 3]));
        let mut tick = base.clone();
        for y in 345..353 {
            base.put_pixel(580, y, image::Rgb([10; 3]));
            tick.put_pixel(610, y, image::Rgb([10; 3]));
        }
        let original = Fingerprint::new(&base);
        assert!(original.same(&Fingerprint::new(&tick)));
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
            .encode_image(&base)
            .unwrap();
        assert!(original.same(&Fingerprint::new(
            &image::load_from_memory(&jpeg).unwrap().into_rgb8()
        )));
    }

    #[test]
    fn merges_noise_and_pointer_motion_but_keeps_ink() {
        let mut base = RgbImage::from_pixel(640, 360, image::Rgb([240; 3]));
        let mut moved = base.clone();
        for y in 0..10 {
            for x in 0..=y / 2 {
                base.put_pixel(100 + x, 100 + y, image::Rgb([0; 3]));
                moved.put_pixel(103 + x, 101 + y, image::Rgb([0; 3]));
            }
        }
        let original = Fingerprint::new(&base);
        for x in 20..24 {
            base.put_pixel(x, 20, image::Rgb([198; 3]));
        }
        assert!(original.same(&Fingerprint::new(&base)));
        assert!(original.same(&Fingerprint::new(&moved)));
        for x in 10..19 {
            base.put_pixel(x, 100, image::Rgb([0; 3]));
        }
        assert!(!original.same(&Fingerprint::new(&base)));
    }
    #[test]
    fn preserves_pixels_and_local_annotations_and_merges_nonadjacent_duplicate() {
        let base = RgbImage::from_pixel(640, 360, image::Rgb([240, 240, 240]));
        let mut annotated = base.clone();
        for y in 13..17 {
            for x in 11..15 {
                annotated.put_pixel(x, y, image::Rgb([220, 20, 70]));
            }
        }
        let path = std::env::temp_dir().join(format!("buaa-pdf-test-{}.pdf", std::process::id()));
        let mut pdf = SlidePdf::create(&path, &"0".repeat(64)).unwrap();
        let bytes = png(&base);
        pdf.add(&bytes, 1).unwrap();
        pdf.add(&png(&annotated), 6).unwrap();
        pdf.add(&bytes, 11).unwrap();
        assert_eq!(pdf.finish().unwrap(), 2);
        drop(pdf);
        let result = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let marker = b"stream\n";
        let first = result
            .windows(marker.len())
            .position(|chunk| chunk == marker)
            .unwrap()
            + marker.len();
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(&result[first..])
            .read_to_end(&mut raw)
            .unwrap();
        assert_eq!(raw, *base.as_raw());
        assert!(result.windows(18).any(|s| s == b"00:00:01, 00:00:11"));
        assert!(result.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn embeds_baseline_jpeg_via_dctdecode_and_deduplicates() {
        let base = RgbImage::from_pixel(320, 180, image::Rgb([30, 80, 160]));
        let mut out = Cursor::new(Vec::new());
        base.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        let jpg = out.into_inner();
        let path =
            std::env::temp_dir().join(format!("buaa-pdf-jpg-test-{}.pdf", std::process::id()));
        let mut pdf = SlidePdf::create(&path, &"a".repeat(64)).unwrap();
        pdf.add(&jpg, 2).unwrap();
        pdf.add(&jpg, 9).unwrap();
        assert_eq!(pdf.finish().unwrap(), 1);
        drop(pdf);
        let result = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let text = String::from_utf8_lossy(&result);
        assert!(text.contains("/Filter /DCTDecode"));
        assert!(text.contains("00:00:02, 00:00:09"));
        assert!(result.ends_with(b"%%EOF\n"));
    }
}
