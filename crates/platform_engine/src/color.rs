//! Color profiles for printing that the operating system has, and what they do to colors.

use std::path::PathBuf;

/// Steps from none to all of red, green and blue in the table that `to_ink` fills. Red changes fastest.
pub const GRID: usize = 17;

/// The inks that a press with this profile uses for each color of the grid.
#[cfg(windows)]
pub fn to_ink(srgb: &[u8], press: &[u8]) -> Option<Vec<[f64; 4]>> {
    use ::windows::Win32::UI::ColorSystem::*;

    struct Profile(isize);
    impl Profile {
        fn open(bytes: &[u8]) -> Option<Profile> {
            const SHARE_READ: u32 = 1;
            const OPEN_EXISTING: u32 = 3;
            let p = PROFILE { dwType: PROFILE_MEMBUFFER, pProfileData: bytes.as_ptr() as *mut _, cbDataSize: bytes.len() as u32 };
            // SAFETY: Windows copies the bytes, which it is only asked to read.
            let handle = unsafe { OpenColorProfileW(&p, PROFILE_READ, SHARE_READ, OPEN_EXISTING) };
            (handle != 0).then_some(Profile(handle))
        }
    }
    impl Drop for Profile {
        fn drop(&mut self) {
            // SAFETY: opened by us, closed once.
            let _ = unsafe { CloseColorProfile(Some(self.0)) };
        }
    }

    let (from, to) = (Profile::open(srgb)?, Profile::open(press)?);
    let intents = [INTENT_RELATIVE_COLORIMETRIC, INTENT_RELATIVE_COLORIMETRIC];
    // SAFETY: both profiles are open, and the transform does not need them afterwards.
    let transform = unsafe { CreateMultiProfileTransform(&[from.0, to.0], &intents, BEST_MODE, INDEX_DONT_CARE) };
    if transform == 0 {
        return None;
    }
    let level = |i: usize| (i * 65_535 / (GRID - 1)) as u16;
    let colors: Vec<COLOR> = (0..GRID * GRID * GRID)
        .map(|i| COLOR { rgb: RGBCOLOR { red: level(i % GRID), green: level(i / GRID % GRID), blue: level(i / GRID / GRID) } })
        .collect();
    let mut inks = vec![COLOR::default(); colors.len()];
    // SAFETY: both lists have as many colors as stated, and the transform is released once.
    let done = unsafe {
        let done = TranslateColors(transform, colors.as_ptr(), colors.len() as u32, COLOR_RGB, inks.as_mut_ptr(), COLOR_CMYK);
        let _ = DeleteColorTransform(transform);
        done.as_bool()
    };
    done.then(|| {
        // SAFETY: Windows filled every entry as CMYK, and any bits are valid numbers.
        let read = |c: &COLOR| unsafe { [c.cmyk.cyan, c.cmyk.magenta, c.cmyk.yellow, c.cmyk.black] };
        inks.iter().map(|c| read(c).map(|v| v as f64 / 65_535.0)).collect()
    })
}

#[cfg(not(windows))]
pub fn to_ink(_: &[u8], _: &[u8]) -> Option<Vec<[f64; 4]>> {
    None
}

/// Every color profile that is installed.
pub fn profiles() -> Vec<PathBuf> {
    let Some(folder) = folder() else { return vec![] };
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    let mut out: Vec<PathBuf> = files
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("icc") || e.eq_ignore_ascii_case("icm")))
        .collect();
    out.sort();
    out
}

#[cfg(windows)]
fn folder() -> Option<PathBuf> {
    use ::windows::core::{PCWSTR, PWSTR};
    use ::windows::Win32::UI::ColorSystem::GetColorDirectoryW;
    let mut name = [0u16; 512];
    let mut size = size_of_val(&name) as u32;
    // SAFETY: `size` says how many bytes `name` has.
    let found = unsafe { GetColorDirectoryW(PCWSTR::null(), Some(PWSTR(name.as_mut_ptr())), &mut size) };
    let end = name.iter().position(|c| *c == 0)?;
    found.as_bool().then(|| String::from_utf16_lossy(&name[..end]).into())
}

#[cfg(not(windows))]
fn folder() -> Option<PathBuf> {
    Some("/usr/share/color/icc".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_turns_screen_colors_into_inks() {
        let read = |name: &str| std::fs::read(profiles().into_iter().find(|p| p.ends_with(name)).unwrap()).unwrap();
        let table = to_ink(&read("sRGB Color Space Profile.icm"), &read("RSWOP.icm")).unwrap();
        let total = |i: usize| table[i].iter().sum::<f64>();
        assert_eq!(table.len(), GRID * GRID * GRID);
        assert!(total(table.len() - 1) < 0.05, "white is as good as bare paper");
        assert!(table[0][3] > 0.9 && total(0) < 3.3, "black is dark, within what the press takes");
        let red = table[GRID - 1];
        assert!(red[0] < 0.1 && red[1] > 0.9 && red[2] > 0.9, "{red:?}");
        assert!(to_ink(b"no profile", b"at all").is_none());
    }
}