//! Smaller copies of gallery photos. Uploads keep their original size
//! (often 3-15 MB), which is far too heavy for the photo grid and the
//! viewer on a phone. Next to `photo.jpg` this writes
//! `photo.w640.jpg` (grid) and `photo.w1440.jpg` (viewer, only when the
//! original is larger), turned upright from the EXIF orientation. Pages use
//! a copy when its file exists and fall back to the original.

use std::path::Path;
use std::sync::LazyLock;

use image::{DynamicImage, ImageDecoder, ImageReader};

pub const SMALL: u32 = 640;
pub const LARGE: u32 = 1440;
const QUALITY: u8 = 82;

/// One resize at a time: decoding a 12 MP photo takes ~40 MB and a second
/// or two of a Raspberry Pi core.
static LOCK: LazyLock<tokio::sync::Semaphore> = LazyLock::new(|| tokio::sync::Semaphore::new(1));

/// `gallery/2026/12/abc.png` -> `gallery/2026/12/abc.w640.jpg`.
pub fn variant_path(relative: &str, width: u32) -> String {
    let stem = match relative.rfind('.') {
        Some(dot) if !relative[dot..].contains('/') => &relative[..dot],
        _ => relative,
    };
    format!("{stem}.w{width}.jpg")
}

/// Whether a media file is itself a copy made here.
pub fn is_variant(relative: &str) -> bool {
    [SMALL, LARGE].iter().any(|w| relative.ends_with(&format!(".w{w}.jpg")))
}

/// Make the missing copies of one photo. Returns how many were written.
pub fn make_variants(media_root: &Path, relative: &str) -> anyhow::Result<usize> {
    let wanted: Vec<u32> = [SMALL, LARGE].into_iter().filter(|w| !media_root.join(variant_path(relative, *w)).exists()).collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    let mut decoder = ImageReader::open(media_root.join(relative))?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let img = DynamicImage::from_decoder(decoder)?;
    let long = img.width().max(img.height());
    // Shrink first, then turn upright: rotating the decoded original copies
    // all of it again (a 108 MP phone photo is ~320 MB decoded), which on the
    // Raspberry Pi doubled the peak memory of one upload. The copies fit a
    // square box, so the result is the same either way round.
    let mut base = if long > LARGE {
        let shrunk = img.thumbnail(LARGE, LARGE);
        drop(img);
        shrunk
    } else {
        img
    };
    base.apply_orientation(orientation);
    let base_long = base.width().max(base.height());
    let mut written = 0;
    for width in wanted {
        // No upscaled copy: the viewer uses the original when it is small.
        if width == LARGE && long <= LARGE {
            continue;
        }
        let small = if base_long > width { base.thumbnail(width, width) } else { base.clone() };
        let rgb = DynamicImage::ImageRgb8(small.to_rgb8());
        let target = media_root.join(variant_path(relative, width));
        let tmp = target.with_extension("jpg.tmp");
        let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        rgb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY))?;
        drop(out);
        std::fs::rename(&tmp, &target)?;
        written += 1;
    }
    Ok(written)
}

/// Make copies for freshly stored photos in the background, so the upload
/// answers at once (pages show the original until the copy exists).
pub fn spawn(media_root: std::path::PathBuf, paths: Vec<String>) {
    tokio::spawn(async move {
        let Ok(_permit) = LOCK.acquire().await else { return };
        let result = tokio::task::spawn_blocking(move || {
            for path in &paths {
                if let Err(e) = make_variants(&media_root, path) {
                    tracing::warn!("thumbnail for {path} failed: {e:#}");
                }
            }
        })
        .await;
        if let Err(e) = result {
            tracing::warn!("thumbnail task failed: {e}");
        }
    });
}

/// URL of the copy of `width` if it exists, else of the original (not made
/// yet, or the original is already small).
pub fn url_or_original(media_root: &Path, relative: &str, width: u32) -> String {
    let variant = variant_path(relative, width);
    let path = if media_root.join(&variant).exists() { variant.as_str() } else { relative };
    crate::handlers::gallery::media_url(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(variant_path("gallery/2026/12/abc.png", 640), "gallery/2026/12/abc.w640.jpg");
        assert_eq!(variant_path("gallery/x.y/abc", 1440), "gallery/x.y/abc.w1440.jpg");
        assert!(is_variant("gallery/abc.w640.jpg") && !is_variant("gallery/abc.jpg"));
    }

    #[test]
    fn copies_are_upright_and_small() {
        let dir = std::env::temp_dir().join(format!("us-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 2000x1000 landscape stored with EXIF orientation 6 (shown portrait).
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2000, 1000, image::Rgb([10, 20, 30])).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
        let jpeg = jpeg.into_inner();
        let tiff: &[u8] = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut file = jpeg[..2].to_vec();
        file.extend([0xff, 0xe1]);
        file.extend(((tiff.len() + 8) as u16).to_be_bytes());
        file.extend(b"Exif\0\0");
        file.extend(tiff);
        file.extend(&jpeg[2..]);
        std::fs::write(dir.join("p.jpg"), &file).unwrap();
        assert_eq!(make_variants(&dir, "p.jpg").unwrap(), 2);
        let small = image::open(dir.join("p.w640.jpg")).unwrap();
        assert_eq!((small.width(), small.height()), (320, 640));
        let large = image::open(dir.join("p.w1440.jpg")).unwrap();
        assert_eq!((large.width(), large.height()), (720, 1440));
        assert_eq!(make_variants(&dir, "p.jpg").unwrap(), 0, "nothing left to make");
        assert!(url_or_original(&dir, "p.jpg", SMALL).ends_with("p.w640.jpg"));
        assert!(url_or_original(&dir, "q.jpg", SMALL).ends_with("/q.jpg"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
