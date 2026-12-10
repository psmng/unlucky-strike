//! Removes location (GPS) data from uploaded photos without touching the
//! picture: phone photos carry the place they were taken in EXIF, and
//! gallery files are public.
//!
//! Every edit keeps the file's length and layout (the GPS block is zeroed
//! and its pointer dropped inside the same EXIF segment), so offsets that
//! other parts of the file rely on, such as the MPF index of HDR gain-map
//! JPEGs, stay valid. Orientation, date taken and camera data are kept.

/// The photo without location data, or `None` when it had none (or is a
/// format we leave alone).
pub fn strip_location(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = bytes.to_vec();
    let changed = if out.starts_with(&[0xff, 0xd8, 0xff]) {
        scrub_jpeg_file(&mut out)
    } else if out.starts_with(b"\x89PNG\r\n\x1a\n") {
        scrub_png(&mut out)
    } else if out.len() >= 12 && &out[0..4] == b"RIFF" && &out[8..12] == b"WEBP" {
        scrub_webp(&mut out)
    } else {
        false
    };
    changed.then_some(out)
}

/// Whether the photo still has GPS data (used by tests and the cleanup command).
pub fn has_location(bytes: &[u8]) -> bool {
    strip_location(bytes).is_some()
}

fn scrub_jpeg_file(buf: &mut [u8]) -> bool {
    let Some((mut changed, scan_start)) = scrub_jpeg_at(buf, 0) else { return false };
    // Further images after the first (MPF: HDR gain map, depth map) have
    // their own headers. FF D8 FF cannot occur inside entropy-coded data
    // (an FF there is always followed by 00 or a restart marker).
    let mut pos = scan_start;
    while let Some(i) = find(&buf[pos..], &[0xff, 0xd8, 0xff]) {
        let start = pos + i;
        match scrub_jpeg_at(buf, start) {
            Some((c, next)) => {
                changed |= c;
                pos = next.max(start + 3);
            }
            None => pos = start + 3,
        }
    }
    changed
}

/// Scrub the header segments of the JPEG starting at `start`. Returns
/// whether anything changed and where its scan data begins.
fn scrub_jpeg_at(buf: &mut [u8], start: usize) -> Option<(bool, usize)> {
    let mut pos = start + 2;
    let mut changed = false;
    loop {
        // Fill bytes before a marker.
        while pos < buf.len() && buf[pos] == 0xff && buf.get(pos + 1) == Some(&0xff) {
            pos += 1;
        }
        if pos + 2 > buf.len() || buf[pos] != 0xff {
            return None;
        }
        let marker = buf[pos + 1];
        if marker == 0xda || marker == 0xd9 {
            return Some((changed, pos));
        }
        if (0xd0..=0xd7).contains(&marker) || marker == 0x01 {
            pos += 2;
            continue;
        }
        if pos + 4 > buf.len() {
            return None;
        }
        let len = u16::from_be_bytes([buf[pos + 2], buf[pos + 3]]) as usize;
        if len < 2 || pos + 2 + len > buf.len() {
            return None;
        }
        let payload = pos + 4..pos + 2 + len;
        if marker == 0xe1 {
            let seg = &mut buf[payload];
            if seg.starts_with(b"Exif\0\0") {
                changed |= scrub_tiff_or_blank(&mut seg[6..]);
            } else if seg.starts_with(b"http://ns.adobe.com/") && find(seg, b"GPS").is_some() {
                // XMP with location fields: blank the packet (padding is
                // allowed in XMP), keeping the segment length.
                let body = find(seg, b"\0").map(|i| i + 1).unwrap_or(seg.len());
                seg[body..].fill(b' ');
                changed = true;
            }
        }
        pos += 2 + len;
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Remove GPS from a TIFF/EXIF block in place. If the block cannot be read
/// safely it is zeroed: losing the other EXIF fields is better than
/// publishing a location.
fn scrub_tiff_or_blank(tiff: &mut [u8]) -> bool {
    match scrub_tiff(tiff) {
        Some(changed) => changed,
        None => {
            if tiff.iter().all(|b| *b == 0) {
                return false;
            }
            tiff.fill(0);
            true
        }
    }
}

const GPS_IFD_POINTER: u16 = 0x8825;

fn scrub_tiff(t: &mut [u8]) -> Option<bool> {
    if t.len() < 8 {
        return None;
    }
    let little = match &t[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let rd16 = |t: &[u8], p: usize| -> Option<u16> {
        let b = t.get(p..p + 2)?;
        Some(if little { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
    };
    let rd32 = |t: &[u8], p: usize| -> Option<u32> {
        let b = t.get(p..p + 4)?;
        let a = [b[0], b[1], b[2], b[3]];
        Some(if little { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) })
    };
    let wr16 = |t: &mut [u8], p: usize, v: u16| {
        t[p..p + 2].copy_from_slice(&if little { v.to_le_bytes() } else { v.to_be_bytes() });
    };
    if rd16(t, 2)? != 42 {
        return None;
    }
    let ifd0 = rd32(t, 4)? as usize;
    let n = rd16(t, ifd0)? as usize;
    let entries = ifd0 + 2;
    // Entries plus the next-IFD offset must be inside the block.
    if entries + n * 12 + 4 > t.len() {
        return None;
    }
    let Some(idx) = (0..n).find(|i| rd16(t, entries + i * 12) == Some(GPS_IFD_POINTER)) else {
        return Some(false);
    };
    let gps = rd32(t, entries + idx * 12 + 8)? as usize;

    // Zero the GPS IFD: its out-of-line values, then the entries.
    if let Some(m) = rd16(t, gps).map(usize::from) {
        if gps + 2 + m * 12 <= t.len() {
            for j in 0..m {
                let e = gps + 2 + j * 12;
                let kind = rd16(t, e + 2)?;
                let count = rd32(t, e + 4)? as usize;
                let size = count.saturating_mul(match kind {
                    1 | 2 | 6 | 7 => 1,
                    3 | 8 => 2,
                    4 | 9 | 11 => 4,
                    5 | 10 | 12 => 8,
                    _ => 0,
                });
                if size > 4 {
                    let off = rd32(t, e + 8)? as usize;
                    if let Some(end) = off.checked_add(size).filter(|end| *end <= t.len()) {
                        t[off..end].fill(0);
                    }
                }
            }
            let end = (gps + 2 + m * 12 + 4).min(t.len());
            t[gps..end].fill(0);
        } else {
            return None;
        }
    }

    // Drop the pointer from IFD0: later entries and the next-IFD offset
    // move up one slot, the freed 12 bytes become zeros.
    let from = entries + (idx + 1) * 12;
    let tail_end = entries + n * 12 + 4;
    t.copy_within(from..tail_end, from - 12);
    t[tail_end - 12..tail_end].fill(0);
    wr16(t, ifd0, (n - 1) as u16);
    Some(true)
}

fn scrub_png(buf: &mut [u8]) -> bool {
    let mut pos = 8;
    let mut changed = false;
    while pos + 12 <= buf.len() {
        let len = u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
        let Some(end) = (pos + 12).checked_add(len).filter(|e| *e <= buf.len()) else { break };
        let kind = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        if &kind == b"eXIf" && scrub_tiff_or_blank(&mut buf[pos + 8..pos + 8 + len]) {
            let crc = crc32fast::hash(&buf[pos + 4..pos + 8 + len]);
            buf[pos + 8 + len..end].copy_from_slice(&crc.to_be_bytes());
            changed = true;
        }
        if &kind == b"IEND" {
            break;
        }
        pos = end;
    }
    changed
}

fn scrub_webp(buf: &mut [u8]) -> bool {
    let mut pos = 12;
    let mut changed = false;
    while pos + 8 <= buf.len() {
        let len = u32::from_le_bytes([buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]]) as usize;
        let Some(end) = (pos + 8).checked_add(len).filter(|e| *e <= buf.len()) else { break };
        if &buf[pos..pos + 4] == b"EXIF" {
            let data = &mut buf[pos + 8..end];
            let skip = if data.starts_with(b"Exif\0\0") { 6 } else { 0 };
            changed |= scrub_tiff_or_blank(&mut data[skip..]);
        }
        pos = end + (len & 1);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Big-endian TIFF: IFD0 with Orientation, a GPS pointer and DateTime,
    /// and a GPS IFD with latitude (out-of-line rationals).
    fn tiff_with_gps() -> Vec<u8> {
        let mut t = Vec::new();
        t.extend(b"MM\0\x2a\0\0\0\x08");
        // IFD0 at 8: 3 entries.
        t.extend(3u16.to_be_bytes());
        t.extend([0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0]); // Orientation = 6
        t.extend([0x01, 0x32, 0, 2, 0, 0, 0, 20]); // DateTime, 20 ASCII at 62
        t.extend(62u32.to_be_bytes());
        t.extend([0x88, 0x25, 0, 4, 0, 0, 0, 1]); // GPS pointer -> 82
        t.extend(82u32.to_be_bytes());
        t.extend(0u32.to_be_bytes()); // next IFD
        assert_eq!(t.len(), 50);
        t.resize(62, 0);
        t.extend(b"2026:11:28 09:15:00\0");
        assert_eq!(t.len(), 82);
        // GPS IFD at 82: LatitudeRef "N", Latitude 3 rationals at 112.
        t.extend(2u16.to_be_bytes());
        t.extend([0, 1, 0, 2, 0, 0, 0, 2, b'N', 0, 0, 0]);
        t.extend([0, 2, 0, 5, 0, 0, 0, 3]);
        t.extend(112u32.to_be_bytes());
        t.extend(0u32.to_be_bytes());
        assert_eq!(t.len(), 112);
        for v in [37u32, 1, 33, 1, 1234, 100] {
            t.extend(v.to_be_bytes());
        }
        t
    }

    fn jpeg_with(tiff: &[u8]) -> Vec<u8> {
        let mut j = vec![0xff, 0xd8];
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(tiff);
        j.extend([0xff, 0xe1]);
        j.extend(((app1.len() + 2) as u16).to_be_bytes());
        j.extend(app1);
        j.extend([0xff, 0xda, 0, 2, 0x12, 0x34, 0xff, 0x00, 0x56, 0xff, 0xd9]);
        j
    }

    #[test]
    fn jpeg_gps_removed_rest_kept() {
        let tiff = tiff_with_gps();
        let jpeg = jpeg_with(&tiff);
        let out = strip_location(&jpeg).expect("changed");
        assert_eq!(out.len(), jpeg.len());
        let t = &out[12..12 + tiff.len()];
        assert_eq!(&t[8..10], &[0, 2], "two IFD0 entries left");
        assert_eq!(&t[10..12], &[0x01, 0x12], "orientation kept");
        assert_eq!(&t[22..24], &[0x01, 0x32], "date kept");
        assert_eq!(&t[34..38], &[0, 0, 0, 0], "next IFD offset moved up");
        assert!(t[82..].iter().all(|b| *b == 0), "GPS IFD and values zeroed");
        assert_eq!(&t[62..81], b"2026:11:28 09:15:00");
        assert_eq!(&out[out.len() - 11..], &jpeg[jpeg.len() - 11..], "scan data untouched");
        assert!(strip_location(&out).is_none(), "nothing left to strip");
    }

    #[test]
    fn little_endian_and_second_image() {
        // Little-endian copy of the same TIFF, as a second (MPF) image.
        let be = tiff_with_gps();
        let mut le = b"II\x2a\0\x08\0\0\0".to_vec();
        le.extend(3u16.to_le_bytes());
        for (tag, kind, count, value) in [(0x0112u16, 3u16, 1u32, 6u32), (0x0132, 2, 20, 62), (0x8825, 4, 1, 82)] {
            le.extend(tag.to_le_bytes());
            le.extend(kind.to_le_bytes());
            le.extend(count.to_le_bytes());
            le.extend(if kind == 3 { (value as u16 as u32).to_le_bytes() } else { value.to_le_bytes() });
        }
        le.extend(0u32.to_le_bytes());
        le.resize(82, 0);
        le.extend(1u16.to_le_bytes());
        le.extend([2, 0, 5, 0, 3, 0, 0, 0]);
        le.extend(100u32.to_le_bytes());
        le.extend(0u32.to_le_bytes());
        le.resize(100, 0);
        le.extend([7u8; 24]);
        let mut file = jpeg_with(&be);
        let second_at = file.len();
        file.extend(jpeg_with(&le));
        let out = strip_location(&file).unwrap();
        let t2 = &out[second_at + 12..];
        assert_eq!(&t2[8..10], &[2, 0]);
        assert!(t2[100..124].iter().all(|b| *b == 0), "second image's latitude zeroed");
    }

    #[test]
    fn no_gps_or_other_files_unchanged() {
        let mut tiff = tiff_with_gps();
        tiff[8..10].copy_from_slice(&2u16.to_be_bytes()); // GPS entry no longer counted
        assert!(strip_location(&jpeg_with(&tiff)).is_none());
        assert!(strip_location(b"GIF89a....").is_none());
        assert!(strip_location(&[0xff, 0xd8, 0xff]).is_none(), "truncated");
    }

    #[test]
    fn unreadable_exif_is_blanked() {
        let mut tiff = tiff_with_gps();
        tiff[4..8].copy_from_slice(&5000u32.to_be_bytes()); // IFD0 out of range
        let out = strip_location(&jpeg_with(&tiff)).unwrap();
        assert!(out[12..12 + tiff.len()].iter().all(|b| *b == 0));
    }

    #[test]
    fn xmp_with_gps_blanked() {
        let mut j = vec![0xff, 0xd8];
        let mut seg = b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta exif:GPSLatitude=\"37,33N\"/>".to_vec();
        let len = seg.len();
        j.extend([0xff, 0xe1]);
        j.extend(((len + 2) as u16).to_be_bytes());
        j.append(&mut seg);
        j.extend([0xff, 0xd9]);
        let out = strip_location(&j).unwrap();
        assert_eq!(out.len(), j.len());
        assert!(find(&out, b"GPS").is_none() && find(&out, b"http://ns.adobe.com/xap/1.0/").is_some());
    }

    #[test]
    fn png_exif_chunk() {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(2, 2).write_to(&mut out, image::ImageFormat::Png).unwrap();
        let png = out.into_inner();
        // Insert an eXIf chunk after IHDR (8 + 25 bytes).
        let tiff = tiff_with_gps();
        let mut chunk = (tiff.len() as u32).to_be_bytes().to_vec();
        chunk.extend(b"eXIf");
        chunk.extend(&tiff);
        chunk.extend(crc32fast::hash(&chunk[4..]).to_be_bytes());
        let mut file = png[..33].to_vec();
        file.extend(&chunk);
        file.extend(&png[33..]);
        let cleaned = strip_location(&file).unwrap();
        let decoded = image::load_from_memory(&cleaned).expect("valid PNG (CRC updated)");
        assert_eq!(decoded.width(), 2);
        assert!(cleaned[41 + 82..41 + tiff.len()].iter().all(|b| *b == 0));
    }
}
