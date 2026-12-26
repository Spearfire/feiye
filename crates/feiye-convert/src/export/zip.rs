//! The few parts of the ZIP format an OOXML package needs.

use feiye_core::{Error, Result};
use std::io::Write;

#[derive(Default)]
pub struct Zip {
    out: Vec<u8>,
    directory: Vec<u8>,
    count: u16,
}

impl Zip {
    /// Already compressed files (pictures) are stored as they are.
    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let stored = name.ends_with(".png") || name.ends_with(".jpg");
        let packed = if stored {
            data.to_vec()
        } else {
            let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
            z.write_all(data)?;
            z.finish()?
        };
        let offset = u32::try_from(self.out.len() + packed.len())
            .map_err(|_| Error::Invalid("The document would be larger than 4 GB.".into()))?
            - packed.len() as u32;
        let mut common = vec![];
        // Needs 2.0, UTF-8 names, method, 1980-01-01.
        for v in [20u16, 0x0800, if stored { 0 } else { 8 }, 0, 0x21] {
            common.extend(v.to_le_bytes());
        }
        for v in [crc.sum(), packed.len() as u32, data.len() as u32] {
            common.extend(v.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        self.out.extend(b"PK\x03\x04");
        self.out.extend(&common);
        self.out.extend(name.as_bytes());
        self.out.extend(packed);
        self.directory.extend(b"PK\x01\x02\x14\0");
        self.directory.extend(&common);
        self.directory.extend([0; 10]);
        self.directory.extend(offset.to_le_bytes());
        self.directory.extend(name.as_bytes());
        self.count += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Vec<u8> {
        let at = self.out.len() as u32;
        self.out.extend(&self.directory);
        self.out.extend(b"PK\x05\x06\0\0\0\0");
        self.out.extend(self.count.to_le_bytes());
        self.out.extend(self.count.to_le_bytes());
        self.out.extend((self.directory.len() as u32).to_le_bytes());
        self.out.extend(at.to_le_bytes());
        self.out.extend([0, 0]);
        self.out
    }
}
