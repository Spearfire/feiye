use super::Copied;
use ::windows::core::{w, Owned, HSTRING, PCWSTR};
use ::windows::Win32::Foundation::{HANDLE, HGLOBAL};
use ::windows::Win32::Storage::FileSystem::GetDriveTypeW;
use ::windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use ::windows::Win32::System::LibraryLoader::SetDllDirectoryW;
use ::windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use ::windows::Win32::System::SystemServices::PROCESS_MITIGATION_IMAGE_LOAD_POLICY;
use ::windows::Win32::System::Threading::{ProcessImageLoadPolicy, SetProcessMitigationPolicy};
use core_engine::{Error, Result};
use std::ffi::OsString;
use std::path::{Component, Path, Prefix};
use std::time::Duration;

const DRIVE_REMOTE: u32 = 4;
const TEXT: u32 = 13;
const DIB: u32 = 8;

fn remote(file: &Path) -> bool {
    match file.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                let root = HSTRING::from(format!("{}:\\", d as char));
                // SAFETY: the string is NUL-terminated and lives through the call.
                unsafe { GetDriveTypeW(&root) == DRIVE_REMOTE }
            }
            _ => false,
        },
        _ => false,
    }
}

/// Code is loaded only from this PC, from Windows before any other folder, and never from the folder of a document.
/// It cannot be undone while the program runs.
pub fn harden() {
    const FROM_NETWORK: u32 = 1;
    const FROM_UNTRUSTED: u32 = 1 << 1;
    const WINDOWS_FIRST: u32 = 1 << 2;
    // Someone may have put the whole app on a network drive.
    let away = std::env::current_exe().is_ok_and(|exe| remote(&exe));
    let mut policy = PROCESS_MITIGATION_IMAGE_LOAD_POLICY::default();
    policy.Anonymous.Flags = FROM_UNTRUSTED | WINDOWS_FIRST | if away { 0 } else { FROM_NETWORK };
    // SAFETY: the policy matches its kind and size, and the string is NUL-terminated.
    unsafe {
        let _ = SetProcessMitigationPolicy(ProcessImageLoadPolicy, (&raw const policy).cast(), size_of_val(&policy));
        let _ = SetDllDirectoryW(w!(""));
    }
}

fn stream(file: &Path) -> OsString {
    let mut s = file.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    s
}
/// Where Windows says a file came from.
pub fn zone(file: &Path) -> Option<u8> {
    let text = std::fs::read(stream(file)).ok()?;
    String::from_utf8_lossy(&text).lines().find_map(|l| l.trim().strip_prefix("ZoneId=")?.parse().ok())
}
/// Drives that cannot keep the mark go without it.
pub fn mark(file: &Path, zone: u8) {
    let _ = std::fs::write(stream(file), format!("[ZoneTransfer]\r\nZoneId={zone}\r\n"));
}

struct Open;
impl Open {
    fn new() -> Result<Open> {
        // Another program may be using the clipboard for a moment.
        for _ in 0..20 {
            // SAFETY: closed again when this is dropped.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Open);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(Error::Unsupported("Another program is using the clipboard. Try again.".into()))
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this thread opened it.
        let _ = unsafe { CloseClipboard() };
    }
}

fn put(format: u32, bytes: &[u8]) -> ::windows::core::Result<()> {
    // SAFETY: the block is as large as what is written to it, and Windows owns it once it is on the clipboard.
    unsafe {
        let block: Owned<HGLOBAL> = Owned::new(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?);
        let to = GlobalLock(*block);
        if to.is_null() {
            return Err(::windows::core::Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.cast(), bytes.len());
        let _ = GlobalUnlock(*block);
        SetClipboardData(format, Some(HANDLE(block.0)))?;
        std::mem::forget(block);
    }
    Ok(())
}

fn dib(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    const HEADER: u32 = 40;
    let mut out = Vec::with_capacity(HEADER as usize + bgra.len());
    for v in [HEADER, width, height, 1 | 32 << 16, 0, bgra.len() as u32, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    // The bottom row comes first.
    bgra.chunks_exact(width as usize * 4).rev().for_each(|row| out.extend(row));
    out
}

/// Copies without leaving a trace in the clipboard history of Windows or on the user's other devices.
pub fn copy_quietly(what: Copied) -> Result<()> {
    let (format, bytes) = match what {
        Copied::Text(t) => (TEXT, t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()),
        Copied::Picture { width, height, bgra } => (DIB, dib(width, height, bgra)),
    };
    let quiet: [PCWSTR; 3] = [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")];
    let _open = Open::new()?;
    let all = || -> ::windows::core::Result<()> {
        // SAFETY: the clipboard is open and the names are NUL-terminated.
        unsafe { EmptyClipboard()? };
        for name in quiet {
            put(unsafe { RegisterClipboardFormatW(name) }, &0u32.to_le_bytes())?;
        }
        put(format, &bytes)
    };
    all().map_err(|e| Error::Unsupported(format!("This could not be copied: {}", e.message())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::Win32::System::Threading::{GetCurrentProcess, GetProcessMitigationPolicy};

    #[test]
    fn code_from_elsewhere_is_refused() {
        harden();
        let mut now = PROCESS_MITIGATION_IMAGE_LOAD_POLICY::default();
        let flags = unsafe {
            GetProcessMitigationPolicy(GetCurrentProcess(), ProcessImageLoadPolicy, (&raw mut now).cast(), size_of_val(&now)).unwrap();
            now.Anonymous.Flags
        };
        assert_eq!(flags & 0b111, 0b111);
        assert!(remote(Path::new(r"\\server\share\x.dll")) && remote(Path::new(r"\\?\UNC\server\share\x")) && !remote(Path::new(r"C:\x")));
    }

    #[test]
    fn a_picture_is_turned_the_way_windows_wants_it() {
        let d = dib(1, 2, &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!((d.len(), &d[40..], &d[12..16]), (48, &[5, 6, 7, 8, 1, 2, 3, 4][..], &[1, 0, 32, 0][..]));
    }
}
