//! Windows shell.

use super::*;
use ::windows::core::{w, HSTRING, PCWSTR, PWSTR};
use ::windows::Wdk::System::SystemServices::RtlGetVersion;
use ::windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use ::windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use ::windows::Win32::UI::HiDpi::GetDpiForSystem;
use ::windows::Win32::UI::Shell::{
    AssocQueryStringW, ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW, ASSOCF_NONE,
    ASSOCSTR_EXECUTABLE,
};
use ::windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Name the installer registers under `RegisteredApplications`.
const REGISTERED_NAME: &str = "Song%20PDF%20Viewer";
/// First Windows 11 build whose settings app can jump to one program.
const DEEP_LINK_BUILD: u32 = 22621;

pub struct Explorer;

/// Shell calls need a COM apartment; worker threads usually have none.
fn with_com<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let work = s.spawn(|| {
            // SAFETY: paired with CoUninitialize on the same fresh thread.
            let ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            let out = f();
            if ok {
                unsafe { CoUninitialize() };
            }
            out
        });
        work.join().unwrap_or_else(|p| std::panic::resume_unwind(p))
    })
}

fn execute(target: &str) -> Result<()> {
    let target = HSTRING::from(target);
    // SAFETY: both strings are NUL-terminated and live through the call.
    let code = with_com(|| unsafe { ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL).0 as usize });
    // The documented success test: values up to 32 are error codes.
    if code > 32 { Ok(()) } else { Err(Error::Unsupported("Windows has no program to open this.".into())) }
}

fn version() -> OSVERSIONINFOW {
    let mut v = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    // SAFETY: the size field is set. Unlike GetVersionEx this is not subject to app compatibility shims.
    let _ = unsafe { RtlGetVersion(&mut v) };
    v
}

fn default_pdf_program() -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `len` holds the buffer size in characters.
    let r = unsafe {
        AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, w!(".pdf"), PCWSTR::null(), Some(PWSTR(buf.as_mut_ptr())), &mut len)
    };
    r.ok().ok()?;
    let end = buf.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&buf[..end]).into())
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    }
}

impl Shell for Explorer {
    fn info(&self) -> OsInfo {
        let v = version();
        let name = if v.dwMajorVersion == 10 && v.dwBuildNumber >= 22000 { 11 } else { v.dwMajorVersion };
        let me = std::env::current_exe().ok();
        OsInfo {
            os: "windows",
            version: format!("{name} (build {})", v.dwBuildNumber),
            default_pdf_app: matches!((default_pdf_program(), me), (Some(a), Some(b)) if same_file(&a, &b)),
            scale: Some(unsafe { GetDpiForSystem() } as f64 / 96.0),
        }
    }
    fn open_url(&self, url: &str) -> Result<()> {
        execute(check_url(url)?)
    }
    fn reveal(&self, path: &Path) -> Result<()> {
        // The shell needs an absolute path; canonicalize() would add the \\?\ prefix it rejects.
        let path = HSTRING::from(std::path::absolute(existing(path)?)?.as_os_str());
        with_com(|| unsafe {
            // SAFETY: the item list is freed after use.
            let item = ILCreateFromPathW(&path);
            if item.is_null() {
                return Err(Error::NotFound("The folder could not be opened.".into()));
            }
            let r = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
            r.map_err(|e| Error::Unsupported(format!("The folder could not be opened: {}", e.message())))
        })
    }
    fn choose_default_app(&self) -> Result<()> {
        if version().dwBuildNumber >= DEEP_LINK_BUILD {
            return execute(&format!("ms-settings:defaultapps?registeredAppUser={REGISTERED_NAME}"));
        }
        execute("ms-settings:defaultapps")
    }
    fn font_dirs(&self) -> Vec<PathBuf> {
        let under = |var: &str, rest: &str| std::env::var_os(var).map(|v| PathBuf::from(v).join(rest));
        // Fonts installed "for me only" live in the user's profile.
        [under("WINDIR", "Fonts"), under("LOCALAPPDATA", "Microsoft\\Windows\\Fonts")].into_iter().flatten().collect()
    }
}
