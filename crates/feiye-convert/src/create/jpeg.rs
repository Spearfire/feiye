//! What has to be known about a JPEG to embed it without touching it.

#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub components: u8,
    /// Baseline, extended or progressive with 8 bits: what PDF viewers can decode.
    pub embeddable: bool,
    /// Written by Adobe software, which stores CMYK inverted.
    pub adobe: bool,
    pub dpi: Option<f64>,
    /// EXIF orientation, 1 to 8.
    pub orientation: u8,
    pub icc: Option<Vec<u8>>,
}

impl Info {
    pub fn parse(d: &[u8]) -> Option<Info> {
        if !d.starts_with(&[0xFF, 0xD8]) {
            return None;
        }
        let mut info = Info {
            width: 0,
            height: 0,
            components: 0,
            embeddable: false,
            adobe: false,
            dpi: None,
            orientation: 1,
            icc: None,
        };
        let mut profile: Vec<(u8, Vec<u8>)> = vec![];
        let mut at = 2;
        loop {
            while *d.get(at)? != 0xFF {
                at += 1;
            }
            while *d.get(at)? == 0xFF {
                at += 1;
            }
            let marker = d[at];
            at += 1;
            if matches!(marker, 0x01 | 0xD0..=0xD8) {
                continue;
            }
            if marker == 0xD9 {
                return None;
            }
            let len = u16::from_be_bytes([*d.get(at)?, *d.get(at + 1)?]) as usize;
            let body = d.get(at + 2..at + len.max(2))?;
            at += len.max(2);
            match marker {
                0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                    let &[bits, h1, h0, w1, w0, n, ..] = body else { return None };
                    info.height = u16::from_be_bytes([h1, h0]) as u32;
                    info.width = u16::from_be_bytes([w1, w0]) as u32;
                    info.components = n;
                    info.embeddable =
                        marker <= 0xC2 && bits == 8 && matches!(n, 1 | 3 | 4) && info.width > 0 && info.height > 0;
                }
                0xDA => break,
                0xE0 if body.starts_with(b"JFIF\0") && body.len() >= 12 => {
                    let x = u16::from_be_bytes([body[8], body[9]]) as f64;
                    info.dpi = match body[7] {
                        1 => Some(x),
                        2 => Some(x * 2.54),
                        _ => None,
                    }
                    .or(info.dpi);
                }
                0xE1 if body.starts_with(b"Exif\0\0") => {
                    let (orientation, dpi) = exif(&body[6..]).unwrap_or_default();
                    info.orientation = orientation.filter(|o| (1..=8).contains(o)).unwrap_or(1) as u8;
                    info.dpi = info.dpi.or(dpi);
                }
                0xE2 if body.starts_with(b"ICC_PROFILE\0") && body.len() > 14 => {
                    profile.push((body[12], body[14..].to_vec()));
                }
                0xEE if body.starts_with(b"Adobe") => info.adobe = true,
                _ => {}
            }
        }
        info.dpi = info.dpi.filter(|d| (10.0..=10_000.0).contains(d));
        profile.sort_by_key(|p| p.0);
        let profile: Vec<u8> = profile.into_iter().flat_map(|p| p.1).collect();
        // The profile must describe as many channels as the picture has.
        let space: &[u8] = match info.components {
            1 => b"GRAY",
            3 => b"RGB ",
            _ => b"none",
        };
        info.icc = (profile.get(16..20) == Some(space)).then_some(profile);
        (info.components > 0).then_some(info)
    }
}

/// Orientation and resolution from the main EXIF directory.
fn exif(t: &[u8]) -> Option<(Option<u32>, Option<f64>)> {
    let little = t.starts_with(b"II");
    let short = |at: usize| {
        let b = [*t.get(at)?, *t.get(at + 1)?];
        Some(if little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) } as u32)
    };
    let long = |at: usize| {
        let b: [u8; 4] = t.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    };
    let dir = long(4)? as usize;
    let (mut orientation, mut dpi, mut unit) = (None, None, 2);
    for i in 0..short(dir)? as usize {
        let e = dir + 2 + i * 12;
        match short(e)? {
            0x112 => orientation = short(e + 8),
            0x11A => {
                let at = long(e + 8)? as usize;
                dpi = long(at).zip(long(at + 4)).filter(|r| r.1 > 0).map(|r| r.0 as f64 / r.1 as f64);
            }
            0x128 => unit = short(e + 8)?,
            _ => {}
        }
    }
    Some((orientation, dpi.map(|d| if unit == 3 { d * 2.54 } else { d })))
}
