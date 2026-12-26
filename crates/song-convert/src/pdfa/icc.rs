//! An sRGB profile, computed from the public sRGB definition (IEC 61966-2-1) so that no
//! third-party profile has to be shipped.

pub const NAME: &str = "sRGB IEC61966-2.1";

/// ICC 4.2 display profile with matrix and parametric curves.
pub fn srgb() -> Vec<u8> {
    let fixed = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
    let xyz = |v: [f64; 3]| [b"XYZ \0\0\0\0".to_vec(), v.iter().flat_map(|v| fixed(*v)).collect()].concat();
    let text = |s: &str| {
        let wide: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut v = b"mluc\0\0\0\0\0\0\0\x01\0\0\0\x0CenUS".to_vec();
        v.extend((wide.len() as u32).to_be_bytes());
        v.extend(28u32.to_be_bytes());
        v.extend(wide);
        v
    };
    // Parametric curve type 3: ((x + 0.055) / 1.055)^2.4 above 0.04045, x / 12.92 below.
    let mut curve = b"para\0\0\0\0\0\x03\0\0".to_vec();
    for p in [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045] {
        curve.extend(fixed(p));
    }
    // Primaries and white adapted from D65 to the D50 connection space (Bradford).
    let mut adapt = b"sf32\0\0\0\0".to_vec();
    for v in [1.047882, 0.022918, -0.050217, 0.029587, 0.990479, -0.017059, -0.009232, 0.015076, 0.751678] {
        adapt.extend(fixed(v));
    }
    let tags: [(&[u8; 4], Vec<u8>); 9] = [
        (b"desc", text(NAME)),
        (b"cprt", text("Public domain")),
        (b"wtpt", xyz([0.964203, 1.0, 0.824905])),
        (b"rXYZ", xyz([0.436066, 0.222488, 0.013916])),
        (b"gXYZ", xyz([0.385147, 0.716873, 0.097076])),
        (b"bXYZ", xyz([0.143066, 0.060608, 0.714096])),
        (b"rTRC", curve),
        (b"chad", adapt),
        // Placeholders for green and blue, which share the red curve.
        (b"gTRC", vec![]),
    ];
    let count = tags.len() + 1;
    let mut table = (count as u32).to_be_bytes().to_vec();
    let mut data: Vec<u8> = vec![];
    let start = 128 + 4 + 12 * count;
    let mut curve_entry = [0u8; 8];
    for (sig, body) in &tags {
        let entry = if body.is_empty() {
            curve_entry
        } else {
            let at = (start + data.len()) as u32;
            let mut e = [0; 8];
            e[..4].copy_from_slice(&at.to_be_bytes());
            e[4..].copy_from_slice(&(body.len() as u32).to_be_bytes());
            data.extend(body);
            data.resize(data.len().next_multiple_of(4), 0);
            e
        };
        if *sig == b"rTRC" {
            curve_entry = entry;
        }
        table.extend(*sig);
        table.extend(entry);
    }
    table.extend(b"bTRC");
    table.extend(curve_entry);

    let mut head = vec![0u8; 128];
    let size = (start + data.len()) as u32;
    head[0..4].copy_from_slice(&size.to_be_bytes());
    head[8..12].copy_from_slice(&[4, 0x20, 0, 0]);
    head[12..24].copy_from_slice(b"mntrRGB XYZ ");
    head[24..36].copy_from_slice(&[0x07, 0xE8, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
    head[36..40].copy_from_slice(b"acsp");
    head[68..80].copy_from_slice(&[0, 0, 0xF6, 0xD6, 0, 1, 0, 0, 0, 0, 0xD3, 0x2D]);
    [head, table, data].concat()
}
