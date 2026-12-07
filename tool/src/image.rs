//! PNG decoding and re-encoding: only pixels survive.

use std::io::Cursor;

#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub px: Vec<[u8; 4]>,
}

impl Image {
    pub fn filled(width: u32, height: u32, color: [u8; 4]) -> Image {
        Image {
            width,
            height,
            px: vec![color; (width * height) as usize],
        }
    }
}

/// Resizes the `src` rectangle (x, y, w, h) by averaging the pixels it covers.
fn resize(img: &Image, src: (f64, f64, f64, f64), width: u32, height: u32) -> Image {
    // Range of source pixels behind each output pixel, never empty.
    let span = |i: u32, start: f64, size: f64, n: u32, max: u32| {
        let a = (start + size * i as f64 / n as f64) as u32;
        let b = (start + size * (i + 1) as f64 / n as f64).ceil() as u32;
        let a = a.min(max - 1);
        a..b.clamp(a + 1, max)
    };
    let mut out = Image::filled(width, height, [0; 4]);
    for y in 0..height {
        let rows = span(y, src.1, src.3, height, img.height);
        for x in 0..width {
            let cols = span(x, src.0, src.2, width, img.width);
            // Weighted by alpha, or transparent pixels would bleed.
            let (mut sum, mut alpha, mut n) = ([0u64; 3], 0u64, 0u64);
            for j in rows.clone() {
                for i in cols.clone() {
                    let p = img.px[(j * img.width + i) as usize];
                    for k in 0..3 {
                        sum[k] += p[k] as u64 * p[3] as u64;
                    }
                    alpha += p[3] as u64;
                    n += 1;
                }
            }
            if alpha > 0 {
                let c = sum.map(|s| ((s + alpha / 2) / alpha) as u8);
                out.px[(y * width + x) as usize] = [c[0], c[1], c[2], ((alpha + n / 2) / n) as u8];
            }
        }
    }
    out
}

/// Fills `width`×`height`, cropping what sticks out.
pub fn cover(img: Image, width: u32, height: u32) -> Image {
    if (img.width, img.height) == (width, height) {
        return img;
    }
    let (iw, ih) = (img.width as f64, img.height as f64);
    let scale = (iw / width as f64).min(ih / height as f64);
    let (w, h) = (width as f64 * scale, height as f64 * scale);
    resize(&img, ((iw - w) / 2.0, (ih - h) / 2.0, w, h), width, height)
}

/// Shrinks the image if it does not fit in `width`×`height`.
pub fn fit(img: Image, width: u32, height: u32) -> Image {
    if img.width <= width && img.height <= height {
        return img;
    }
    let (iw, ih) = (img.width as f64, img.height as f64);
    let scale = (iw / width as f64).max(ih / height as f64);
    let size = |v: f64, max: u32| ((v / scale).round() as u32).clamp(1, max);
    resize(&img, (0.0, 0.0, iw, ih), size(iw, width), size(ih, height))
}

/// Dimensions in the header of a valid PNG.
pub fn size(png: &[u8]) -> Option<(u32, u32)> {
    let n = |i| Some(u32::from_be_bytes(png.get(i..i + 4)?.try_into().ok()?));
    Some((n(16)?, n(20)?))
}

/// Decodes a PNG. `check` receives the dimensions before any pixel is
/// decompressed, so an oversized image costs nothing.
pub fn decode(
    bytes: &[u8],
    check: impl Fn(u32, u32) -> Result<(), String>,
) -> Result<Image, String> {
    let bad = |_| "is not a readable PNG".to_string();
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(bad)?;
    let (w, h) = reader.info().size();
    check(w, h)?;
    let size = reader
        .output_buffer_size()
        .ok_or("is not a readable PNG".to_string())?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(bad)?;
    // An APNG may start with a frame smaller than the canvas.
    if (info.width, info.height) != (w, h) {
        return Err("is an unsupported animated PNG".into());
    }
    let data = &buf[..info.buffer_size()];
    let px = match info.color_type {
        png::ColorType::Rgba => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2], p[3]])
            .collect(),
        png::ColorType::Rgb => data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().map(|&p| [p, p, p, 255]).collect(),
        png::ColorType::Indexed => return Err("has an unsupported color type".into()),
    };
    Ok(Image {
        width: w,
        height: h,
        px,
    })
}

/// Writes a PNG made of `IHDR`, `IDAT` and `IEND` only.
pub fn encode(img: &Image) -> Vec<u8> {
    let opaque = img.px.iter().all(|p| p[3] == 255);
    let n = if opaque { 3 } else { 4 };
    let data: Vec<u8> = img.px.iter().flat_map(|p| &p[..n]).copied().collect();
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.width, img.height);
    enc.set_color(if opaque {
        png::ColorType::Rgb
    } else {
        png::ColorType::Rgba
    });
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::High);
    let mut w = enc.write_header().expect("in-memory write");
    w.write_image_data(&data).expect("in-memory write");
    w.finish().expect("in-memory write");
    out
}

/// True if the file has no metadata chunk and nothing after `IEND`.
pub fn is_bare(bytes: &[u8]) -> bool {
    let mut i = 8;
    while let Some(head) = bytes.get(i..i + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        i += 12 + len;
        match &head[4..] {
            b"IHDR" | b"IDAT" => {}
            b"IEND" => return i == bytes.len(),
            _ => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing() {
        // Left half red, right half transparent.
        let mut img = Image::filled(800, 300, [255, 0, 0, 255]);
        for (i, p) in img.px.iter_mut().enumerate() {
            if i % 800 >= 400 {
                *p = [0, 255, 0, 0];
            }
        }
        let c = cover(img.clone(), 400, 240);
        assert_eq!((c.width, c.height, c.px.len()), (400, 240, 400 * 240));
        assert_eq!((c.px[0], c.px[399]), ([255, 0, 0, 255], [0; 4]));
        assert!(c.px.iter().all(|p| p[1] == 0), "no green fringe");
        let f = fit(img, 400, 240);
        assert_eq!((f.width, f.height), (400, 150));
        let tiny = cover(Image::filled(1, 1, [7; 4]), 320, 240);
        assert!(tiny.px.iter().all(|p| *p == [7; 4]));
        let thin = fit(Image::filled(4096, 1, [7; 4]), 400, 240);
        assert_eq!((thin.width, thin.height), (400, 1));
        assert_eq!(size(&encode(&thin)), Some((400, 1)));
    }

    #[test]
    fn round_trip() {
        for a in [255, 40] {
            let img = Image::filled(5, 3, [1, 2, 3, a]);
            let png = encode(&img);
            assert!(is_bare(&png));
            assert_eq!(decode(&png, |_, _| Ok(())).unwrap().px, img.px);
            assert!(!is_bare(&[png, b"hidden".to_vec()].concat()));
        }
    }
}
