//! Settings that whoever looks after this PC has fixed for everybody. Feiye only ever reads them.

#[cfg(windows)]
mod windows {
    use ::windows::core::{w, HSTRING};
    use ::windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};

    fn read(name: &str, kind: REG_ROUTINE_FLAGS, into: &mut [u8]) -> Option<usize> {
        let mut size = into.len() as u32;
        // SAFETY: `size` says how much room `into` has, and Windows writes no more than that.
        let result = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                w!("SOFTWARE\\Policies\\Feiye"),
                &HSTRING::from(name),
                kind,
                None,
                Some(into.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        result.is_ok().then_some(size as usize)
    }

    pub fn switch(name: &str) -> Option<bool> {
        let mut value = [0; 4];
        read(name, RRF_RT_REG_DWORD, &mut value).map(|_| u32::from_le_bytes(value) != 0)
    }

    pub fn text(name: &str) -> Option<String> {
        let mut bytes = [0; 4096];
        let size = read(name, RRF_RT_REG_SZ, &mut bytes)?;
        let wide: Vec<u16> = bytes[..size].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(String::from_utf16_lossy(&wide).trim_end_matches('\0').to_string())
    }
}

#[cfg(windows)]
pub use self::windows::{switch, text};

#[cfg(not(windows))]
pub fn switch(_: &str) -> Option<bool> {
    None
}
#[cfg(not(windows))]
pub fn text(_: &str) -> Option<String> {
    None
}
