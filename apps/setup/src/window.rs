//! The progress dialog, which is one that Windows provides, and starting what was downloaded.

use feiye_setup::{Channel, Problem};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use windows::core::{w, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, S_OK, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, IDCANCEL, IDRETRY};

const TITLE: PCWSTR = w!("Feiye Setup");
/// The number build.rs gives the icon.
const ICON: PCWSTR = PCWSTR(1 as _);

#[derive(Default)]
struct Work {
    percent: AtomicUsize,
    result: OnceLock<Result<Vec<u8>, Problem>>,
}

pub fn run() {
    loop {
        let work = Arc::new(Work::default());
        let mine = work.clone();
        std::thread::spawn(move || {
            let result = Channel::of_the_app()
                .and_then(|c| c.newest(|share| mine.percent.store((share * 100.0) as usize, Ordering::Relaxed)));
            let _ = mine.result.set(result);
        });
        show_progress(&work);
        // Cancelled when there is no result yet. The download ends with this program.
        let Some(result) = work.result.get() else { return };
        match result.as_ref().map_err(Clone::clone).and_then(|data| install(data)) {
            Ok(()) => return,
            Err(problem) if again(&problem) => {}
            Err(_) => return,
        }
    }
}

fn show_progress(work: &Work) {
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hInstance: unsafe { GetModuleHandleW(None) }.map(|m| HINSTANCE(m.0)).unwrap_or_default(),
        dwFlags: TDF_SHOW_PROGRESS_BAR | TDF_CALLBACK_TIMER | TDF_CAN_BE_MINIMIZED,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: TITLE,
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: ICON },
        pszMainInstruction: w!("Getting the newest version"),
        pszContent: w!("The installer opens as soon as it has arrived."),
        pfCallback: Some(tick),
        lpCallbackData: work as *const Work as isize,
        ..Default::default()
    };
    let _ = unsafe { TaskDialogIndirect(&config, None, None, None) };
}

/// Windows calls this about five times a second.
unsafe extern "system" fn tick(dialog: HWND, event: TASKDIALOG_NOTIFICATIONS, _: WPARAM, _: LPARAM, work: isize) -> HRESULT {
    if event == TDN_TIMER {
        // SAFETY: `show_progress` holds on to it until the dialog is gone.
        let work = unsafe { &*(work as *const Work) };
        let send = |message: TASKDIALOG_MESSAGES, value: usize| unsafe {
            SendMessageW(dialog, message.0 as u32, Some(WPARAM(value)), Some(LPARAM(0)))
        };
        send(TDM_SET_PROGRESS_BAR_POS, work.percent.load(Ordering::Relaxed));
        if work.result.get().is_some() {
            send(TDM_CLICK_BUTTON, IDCANCEL.0 as usize);
        }
    }
    S_OK
}

/// Runs the installer from a folder of its own and clears up after it.
fn install(data: &[u8]) -> Result<(), Problem> {
    let folder = std::env::temp_dir().join(format!("feiye-setup-{}", std::process::id()));
    let program = folder.join("Feiye-setup.exe");
    let started = std::fs::create_dir(&folder)
        .and_then(|()| std::fs::write(&program, data))
        .and_then(|()| Command::new(&program).status());
    let _ = std::fs::remove_dir_all(&folder);
    started.map(|_| ()).map_err(|_| Problem::NotStarted)
}

fn again(problem: &Problem) -> bool {
    let text = HSTRING::from(problem.to_string());
    let buttons = TDCBF_RETRY_BUTTON | TDCBF_CLOSE_BUTTON;
    let mut answer = 0;
    let shown = unsafe { TaskDialog(None, None, TITLE, w!("Feiye was not installed"), &text, buttons, TD_ERROR_ICON, Some(&mut answer)) };
    shown.is_ok() && answer == IDRETRY.0
}
