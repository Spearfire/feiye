use core_engine::{Error, Result};
use std::path::{Path, PathBuf};

/// Lets somebody scan with the dialog of the system. The pages end up as pictures in `folder`. None means it was called off.
#[cfg(not(windows))]
pub fn scan(_folder: &Path) -> Result<Vec<PathBuf>> {
    Err(Error::Unsupported("Scanning works on Windows only. Scan with another program, then open the pictures here.".into()))
}

#[cfg(windows)]
pub fn scan(folder: &Path) -> Result<Vec<PathBuf>> {
    let owner = windows::front();
    crate::shell::windows::with_com(|| windows::ask(owner, folder))
}

#[cfg(windows)]
mod windows {
    use super::*;
    use ::windows::core::{Error as Fault, BSTR, HRESULT};
    use ::windows::Win32::Devices::ImageAcquisition::*;
    use ::windows::Win32::Foundation::HWND;
    use ::windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_LOCAL_SERVER};
    use ::windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    const SCANNER: i32 = 1;

    /// The window of this program that is in front, for the dialog to belong to.
    pub fn front() -> isize {
        // SAFETY: both calls only read, and `process` lives through the second.
        unsafe {
            let window = GetForegroundWindow();
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            if process == std::process::id() { window.0 as isize } else { 0 }
        }
    }

    pub fn ask(owner: isize, folder: &Path) -> Result<Vec<PathBuf>> {
        let owner = HWND(owner as *mut _);
        let folder = BSTR::from(folder.to_string_lossy().as_ref());
        let (mut device, mut count, mut list, mut item) = (BSTR::new(), 0i32, std::ptr::null_mut::<BSTR>(), None);
        // SAFETY: COM runs on this thread, and everything that is handed over lives through the calls.
        unsafe {
            let manager: IWiaDevMgr2 = CoCreateInstance(&WiaDevMgr2, None, CLSCTX_LOCAL_SERVER).map_err(explain)?;
            manager.SelectDeviceDlgID(owner, SCANNER, 0, &mut device).map_err(explain)?;
            if device.is_empty() {
                return Ok(vec![]);
            }
            let done = manager.GetImageDlg(0, &device, owner, &folder, &BSTR::from("Scan"), &mut count, &mut list, &mut item);
            // The strings and the list that holds them were allocated for us.
            let names: Vec<BSTR> = (0..count.max(0) as usize).filter(|_| !list.is_null()).map(|i| std::ptr::read(list.add(i))).collect();
            CoTaskMemFree(Some(list.cast()));
            done.map_err(explain)?;
            Ok(names.iter().map(|n| PathBuf::from(n.to_string())).collect())
        }
    }

    fn explain(e: Fault) -> Error {
        const SERVICE_OFF: HRESULT = HRESULT(0x8007_0422_u32 as i32);
        Error::Unsupported(
            match e.code() {
                WIA_S_NO_DEVICE_AVAILABLE => "No scanner was found. Connect one, turn it on and try again.",
                WIA_ERROR_OFFLINE => "The scanner is turned off or not connected.",
                WIA_ERROR_BUSY => "The scanner is busy. Try again in a moment.",
                WIA_ERROR_WARMING_UP => "The scanner is still warming up. Try again in a moment.",
                WIA_ERROR_PAPER_EMPTY => "There is no paper in the scanner.",
                WIA_ERROR_PAPER_JAM | WIA_ERROR_PAPER_PROBLEM => "The paper is stuck in the scanner.",
                WIA_ERROR_COVER_OPEN => "The cover of the scanner is open.",
                WIA_ERROR_USER_INTERVENTION => "The scanner needs your attention. Look at it, then try again.",
                SERVICE_OFF => "The Windows service for scanners (Windows Image Acquisition) is turned off.",
                _ => return Error::Unsupported(format!("The scanner reported a problem: {}", e.message())),
            }
            .into(),
        )
    }
}
