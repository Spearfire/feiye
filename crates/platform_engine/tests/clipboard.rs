#![cfg(windows)]

use platform_engine::guard::{copy_quietly, Copied};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, CreateWindowStationW, SetProcessWindowStation, SetThreadDesktop, DESKTOP_CONTROL_FLAGS};

const ALL: u32 = 0x1000_0000;

fn read(format: u32) -> Option<Vec<u8>> {
    // SAFETY: the clipboard is open while its block is read, and the block is as large as Windows says.
    unsafe {
        OpenClipboard(None).unwrap();
        let bytes = GetClipboardData(format).ok().map(|h| {
            let block = HGLOBAL(h.0);
            let out = std::slice::from_raw_parts(GlobalLock(block).cast::<u8>(), GlobalSize(block)).to_vec();
            let _ = GlobalUnlock(block);
            out
        });
        CloseClipboard().unwrap();
        bytes
    }
}

#[test]
fn copies_stay_out_of_the_history() {
    // A station of its own has a clipboard of its own, so the one of whoever runs this stays as it is.
    unsafe {
        let station = CreateWindowStationW(PCWSTR::null(), 0, ALL, None).unwrap();
        SetProcessWindowStation(station).unwrap();
        SetThreadDesktop(CreateDesktopW(w!("test"), PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), ALL, None).unwrap()).unwrap();
    }
    let quiet = || {
        for name in [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")] {
            assert_eq!(read(unsafe { RegisterClipboardFormatW(name) }).unwrap()[..4], [0; 4]);
        }
    };
    copy_quietly(Copied::Text("Grüße 扉页")).unwrap();
    let text: Vec<u16> = read(13).unwrap().chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|c| *c != 0).collect();
    assert_eq!(String::from_utf16(&text).unwrap(), "Grüße 扉页");
    quiet();

    copy_quietly(Copied::Picture { width: 1, height: 2, bgra: &[1, 2, 3, 255, 4, 5, 6, 255] }).unwrap();
    assert_eq!(read(8).unwrap()[40..48], [4, 5, 6, 255, 1, 2, 3, 255]);
    assert!(unsafe { IsClipboardFormatAvailable(13) }.is_err(), "the text is gone");
    quiet();
}
