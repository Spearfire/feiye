//! Printing through the Windows spooler and GDI.
//!
//! Pages are sent as bitmaps in bands. That is the one drawing call every driver gets right,
//! and it makes the paper match the preview exactly.

use super::*;
use ::windows::core::{Error as WinError, HSTRING, PCWSTR, PWSTR};
use ::windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_PRINT_CANCELLED, HWND};
use ::windows::Win32::Graphics::Gdi::*;
use ::windows::Win32::Graphics::Printing::*;
use ::windows::Win32::Storage::Xps::*;
use ::windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use ::windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IDOK};
use feiye_core::Error;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Pixels rendered in one go.
const BAND_PIXELS: u32 = 16_000_000;
/// Rows per drawing call. Blank strips are skipped, so smaller strips mean smaller spool files.
const STRIP: u32 = 256;
/// Paper numbers are 16-bit; 0 stands for "use width and length".
const CUSTOM_PAPER: i16 = 0;

pub struct Gdi;

fn failed(what: &str) -> Error {
    let e = WinError::from_thread();
    let cancelled = [ERROR_CANCELLED, ERROR_PRINT_CANCELLED].iter().any(|c| e.code() == c.to_hresult());
    if cancelled {
        // Printers that write files ask for a name and report "Cancel" as an error.
        return Error::Cancelled;
    }
    let why = e.message();
    Error::Print(if why.is_empty() || e.code().is_ok() { what.to_string() } else { format!("{what} ({})", why.trim_end()) })
}

/// Byte buffer aligned for any Win32 structure.
struct Buffer(Vec<u64>);

impl Buffer {
    fn new(bytes: usize) -> Buffer {
        Buffer(vec![0; bytes.div_ceil(8)])
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: any u64 is eight valid bytes.
        unsafe { std::slice::from_raw_parts_mut(self.0.as_mut_ptr().cast(), self.0.len() * 8) }
    }
    fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.0.as_ptr().cast(), self.0.len() * 8) }
    }
}

struct PrinterHandle {
    handle: PRINTER_HANDLE,
    name: HSTRING,
}

impl Drop for PrinterHandle {
    fn drop(&mut self) {
        let _ = unsafe { ClosePrinter(self.handle) };
    }
}

impl PrinterHandle {
    fn open(name: &str) -> Result<PrinterHandle> {
        let name = HSTRING::from(name);
        let mut handle = PRINTER_HANDLE::default();
        unsafe { OpenPrinterW(&name, &mut handle, None) }
            .map_err(|_| Error::NotFound(format!("The printer \"{name}\" is not available.")))?;
        Ok(PrinterHandle { handle, name })
    }

    fn properties(&self, window: Option<isize>, out: Option<&mut DevMode>, input: Option<&DevMode>, mode: DEVMODE_FIELD_FLAGS) -> i32 {
        // SAFETY: every DevMode buffer has the size the driver asked for.
        unsafe {
            DocumentPropertiesW(
                window.map(|w| HWND(w as *mut _)),
                self.handle,
                &self.name,
                out.map(|d| d.0 .0.as_mut_ptr().cast()),
                input.map(|d| d.0 .0.as_ptr().cast()),
                mode.0,
            )
        }
    }

    /// The driver's defaults, or the user's remembered settings when they still fit this driver.
    fn devmode(&self, saved: Option<&[u8]>) -> Result<DevMode> {
        let size = self.properties(None, None, None, DEVMODE_FIELD_FLAGS(0));
        if size < size_of::<DEVMODEW>() as i32 {
            return Err(failed("The printer driver did not respond."));
        }
        let mut dm = DevMode(Buffer::new(size as usize));
        if self.properties(None, Some(&mut dm), None, DM_COPY) < 0 {
            return Err(failed("The printer driver did not return its settings."));
        }
        let Some(saved) = saved.filter(|s| s.len() == dm.0.bytes().len()) else { return Ok(dm) };
        let mut old = DevMode(Buffer::new(size as usize));
        old.0.bytes_mut().copy_from_slice(saved);
        // Private driver data from another driver version can crash the driver.
        let id = |d: &DEVMODEW| (d.dmSpecVersion, d.dmDriverVersion, d.dmSize, d.dmDriverExtra);
        Ok(if id(old.get()) == id(dm.get()) { old } else { dm })
    }

    /// Lets the driver check our wishes and bring its private settings in line.
    fn validate(&self, wish: DevMode) -> DevMode {
        let mut out = DevMode(Buffer::new(wish.0.bytes().len()));
        if self.properties(None, Some(&mut out), Some(&wish), DM_MODIFY | DM_COPY) == IDOK.0 { out } else { wish }
    }
}

/// `DEVMODEW` followed by the driver's private data.
struct DevMode(Buffer);

impl DevMode {
    fn get(&self) -> &DEVMODEW {
        // SAFETY: created with at least `size_of::<DEVMODEW>()` aligned bytes; all bit patterns are valid.
        unsafe { &*self.0 .0.as_ptr().cast() }
    }
    fn get_mut(&mut self) -> &mut DEVMODEW {
        unsafe { &mut *self.0 .0.as_mut_ptr().cast() }
    }
    fn as_ptr(&self) -> *const DEVMODEW {
        self.0 .0.as_ptr().cast()
    }

    fn set_media(&mut self, m: &Media) {
        let d = self.get_mut();
        let id = m.paper.as_deref().and_then(|p| p.parse::<u16>().ok());
        // Tenths of a millimetre.
        let tenths = |pt: f64| (pt * 254.0 / 72.0).round().clamp(1.0, i16::MAX as f64) as i16;
        // SAFETY: printers use the first member of the union.
        let p = unsafe { &mut d.Anonymous1.Anonymous1 };
        p.dmOrientation = if m.landscape { DMORIENT_LANDSCAPE } else { DMORIENT_PORTRAIT } as i16;
        p.dmPaperSize = id.map_or(CUSTOM_PAPER, |i| i as i16);
        p.dmPaperWidth = tenths(m.width);
        p.dmPaperLength = tenths(m.height);
        d.dmFields |= DM_ORIENTATION | DM_PAPERSIZE;
        // With a known paper the explicit size would override it on some drivers.
        let size = DM_PAPERWIDTH.0 | DM_PAPERLENGTH.0 | DM_FORMNAME.0;
        d.dmFields = DEVMODE_FIELD_FLAGS(d.dmFields.0 & !size);
        if id.is_none() {
            d.dmFields |= DM_PAPERWIDTH | DM_PAPERLENGTH;
        }
    }

    fn set_ticket(&mut self, t: &Ticket, copies: u32, dpi: Option<u32>, bins: &[Bin]) {
        let d = self.get_mut();
        d.dmColor = if t.color { DMCOLOR_COLOR } else { DMCOLOR_MONOCHROME };
        d.dmDuplex = match t.duplex {
            Duplex::Off => DMDUP_SIMPLEX,
            Duplex::Long => DMDUP_VERTICAL,
            Duplex::Short => DMDUP_HORIZONTAL,
        };
        d.dmCollate = if t.collate { DMCOLLATE_TRUE } else { DMCOLLATE_FALSE };
        // The layout already places several pages on a sheet; the driver must not do it again.
        d.Anonymous2.dmNup = DMNUP_ONEUP;
        d.dmFields |= DM_COLOR | DM_DUPLEX | DM_COLLATE | DM_COPIES | DM_NUP;
        let has = |n: u32| bins.iter().any(|b| b.id == n.to_string());
        let bin = match t.bin.as_deref().and_then(|b| b.parse::<u16>().ok()) {
            Some(b) => Some(b),
            None if t.tray_by_size => [DMBIN_FORMSOURCE, DMBIN_AUTO].into_iter().find(|b| has(*b)).map(|b| b as u16),
            None => None,
        };
        // SAFETY: printers use the first member of the union.
        let p = unsafe { &mut d.Anonymous1.Anonymous1 };
        p.dmCopies = copies as i16;
        if let Some(b) = bin {
            p.dmDefaultSource = b as i16;
            d.dmFields |= DM_DEFAULTSOURCE;
        }
        if let Some(dpi) = dpi {
            p.dmPrintQuality = dpi as i16;
            d.dmYResolution = dpi as i16;
            d.dmFields |= DM_PRINTQUALITY | DM_YRESOLUTION;
        }
    }
}

struct Dc(HDC);

impl Drop for Dc {
    fn drop(&mut self) {
        let _ = unsafe { DeleteDC(self.0) };
    }
}

/// Device geometry. X and Y resolution may differ.
struct Device {
    dpi: (f64, f64),
    offset: (i32, i32),
    physical: (i32, i32),
    printable: (i32, i32),
}

impl Dc {
    fn device(&self) -> Device {
        let cap = |i| unsafe { GetDeviceCaps(Some(self.0), i) };
        let dpi = |i| cap(i).max(72) as f64;
        Device {
            dpi: (dpi(LOGPIXELSX), dpi(LOGPIXELSY)),
            offset: (cap(PHYSICALOFFSETX), cap(PHYSICALOFFSETY)),
            physical: (cap(PHYSICALWIDTH), cap(PHYSICALHEIGHT)),
            printable: (cap(HORZRES), cap(VERTRES)),
        }
    }
}

impl Device {
    fn margins(&self) -> Margins {
        let pt = |px: i32, dpi: f64| (px.max(0) as f64 * 72.0 / dpi * 100.0).round() / 100.0;
        let far = |all: i32, off: i32, usable: i32| if usable > 0 { all - off - usable } else { 0 };
        [
            pt(self.offset.1, self.dpi.1),
            pt(far(self.physical.0, self.offset.0, self.printable.0), self.dpi.0),
            pt(far(self.physical.1, self.offset.1, self.printable.1), self.dpi.1),
            pt(self.offset.0, self.dpi.0),
        ]
    }
}

/// A list-type capability: `count` items of `T`, `width` values each.
fn capability<T: Copy + Default>(name: &HSTRING, dm: Option<&DevMode>, what: PRINTER_DEVICE_CAPABILITIES, width: usize) -> Vec<T> {
    let mode = dm.map(|d| d.as_ptr());
    // The port may be null: the spooler looks it up from the printer name.
    let ask = |out: Option<PWSTR>| unsafe { DeviceCapabilitiesW(name, PCWSTR::null(), what, out, mode) };
    let n = ask(None);
    if n <= 0 || n > 100_000 {
        return vec![];
    }
    // Some drivers report one number and write another; leave headroom.
    let mut buf = vec![T::default(); (n as usize + 64) * width];
    let got = ask(Some(PWSTR(buf.as_mut_ptr().cast())));
    buf.truncate(got.clamp(0, n) as usize * width);
    buf
}

fn flag(name: &HSTRING, dm: Option<&DevMode>, what: PRINTER_DEVICE_CAPABILITIES) -> i32 {
    unsafe { DeviceCapabilitiesW(name, PCWSTR::null(), what, None, dm.map(|d| d.as_ptr())) }
}

/// Fixed-width names have no terminator when they fill the field.
fn names(raw: &[u16], width: usize) -> Vec<String> {
    raw.chunks_exact(width)
        .map(|c| String::from_utf16_lossy(&c[..c.iter().position(|&u| u == 0).unwrap_or(width)]).trim().to_string())
        .collect()
}

fn text(p: PWSTR) -> String {
    if p.is_null() { String::new() } else { unsafe { p.to_string() }.unwrap_or_default() }
}

fn default_printer() -> String {
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    if unsafe { GetDefaultPrinterW(Some(PWSTR(buf.as_mut_ptr())), &mut len) }.as_bool() {
        names(&buf, 512).remove(0)
    } else {
        String::new()
    }
}

fn status_text(status: u32, attributes: u32) -> &'static str {
    const TABLE: [(u32, &str); 14] = [
        (PRINTER_STATUS_PAPER_JAM, "Paper jam"),
        (PRINTER_STATUS_PAPER_OUT, "Out of paper"),
        (PRINTER_STATUS_NO_TONER, "Out of ink or toner"),
        (PRINTER_STATUS_DOOR_OPEN, "Door open"),
        (PRINTER_STATUS_PAPER_PROBLEM, "Paper problem"),
        (PRINTER_STATUS_OUTPUT_BIN_FULL, "Output tray full"),
        (PRINTER_STATUS_USER_INTERVENTION, "Needs attention"),
        (PRINTER_STATUS_OFFLINE, "Offline"),
        (PRINTER_STATUS_NOT_AVAILABLE, "Not available"),
        (PRINTER_STATUS_ERROR, "Error"),
        (PRINTER_STATUS_PAUSED, "Paused"),
        (PRINTER_STATUS_PRINTING, "Printing"),
        (PRINTER_STATUS_BUSY, "Busy"),
        (PRINTER_STATUS_TONER_LOW, "Ink or toner low"),
    ];
    if attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0 {
        return "Offline";
    }
    TABLE.iter().find(|(bit, _)| status & bit != 0).map_or("Ready", |t| t.1)
}

/// Status and location. Blocks for unreachable network printers.
fn details(name: &str) -> Option<(String, String)> {
    let p = PrinterHandle::open(name).ok()?;
    let mut need = 0;
    let _ = unsafe { GetPrinterW(p.handle, 2, None, &mut need) };
    if need == 0 {
        return None;
    }
    let mut buf = Buffer::new(need as usize);
    unsafe { GetPrinterW(p.handle, 2, Some(buf.bytes_mut()), &mut need) }.ok()?;
    // SAFETY: level 2 fills the buffer with one PRINTER_INFO_2W followed by its strings.
    let info = unsafe { &*buf.0.as_ptr().cast::<PRINTER_INFO_2W>() };
    Some((status_text(info.Status, info.Attributes).to_string(), text(info.pLocation)))
}

/// Level 4 answers from the registry and never waits for the network.
fn printer_names() -> Result<Vec<String>> {
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let (mut need, mut count) = (0, 0);
    let _ = unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, None, &mut need, &mut count) };
    if need == 0 {
        return Ok(vec![]);
    }
    let mut buf = Buffer::new(need as usize);
    unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, Some(buf.bytes_mut()), &mut need, &mut count) }
        .map_err(|_| failed("The list of printers is not available."))?;
    // SAFETY: the spooler wrote `count` structures at the start of the buffer.
    let list = unsafe { std::slice::from_raw_parts(buf.0.as_ptr().cast::<PRINTER_INFO_4W>(), count as usize) };
    Ok(list.iter().map(|p| text(p.pPrinterName)).filter(|n| !n.is_empty()).collect())
}

fn bins(name: &HSTRING, dm: Option<&DevMode>) -> Vec<Bin> {
    let ids: Vec<u16> = capability(name, dm, DC_BINS, 1);
    let labels = names(&capability::<u16>(name, dm, DC_BINNAMES, 24), 24);
    ids.iter().zip(labels).filter(|(_, n)| !n.is_empty()).map(|(id, name)| Bin { id: id.to_string(), name }).collect()
}

/// Square resolutions the device offers, ascending.
fn resolutions(name: &HSTRING, dm: Option<&DevMode>) -> Vec<u32> {
    let mut r: Vec<u32> = capability::<i32>(name, dm, DC_ENUMRESOLUTIONS, 2)
        .chunks_exact(2)
        .filter(|p| p[0] == p[1] && (72..=9600).contains(&p[0]))
        .map(|p| p[0] as u32)
        .collect();
    r.sort_unstable();
    r.dedup();
    r
}

/// Drivers may show windows and use COM, so they get a thread with an apartment.
fn on_driver_thread<T: Send>(f: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    std::thread::scope(|s| {
        let t = std::thread::Builder::new().name("print".into()).spawn_scoped(s, || {
            // SAFETY: paired with CoUninitialize on this thread.
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            let out = f();
            if com {
                unsafe { CoUninitialize() };
            }
            out
        })?;
        t.join().unwrap_or_else(|_| Err(Error::Print("the printer driver crashed.".into())))
    })
}

impl PrintBackend for Gdi {
    fn printers(&self) -> Result<Vec<Printer>> {
        let default = default_printer();
        let (send, receive) = std::sync::mpsc::channel();
        let mut list: Vec<Printer> = printer_names()?
            .into_iter()
            .map(|n| Printer { default: n == default, id: n.clone(), name: n, status: "Ready".into(), location: String::new() })
            .collect();
        for (i, p) in list.iter().enumerate() {
            let (send, name) = (send.clone(), p.name.clone());
            // Detached on purpose: an unreachable print server must not hold up the dialog.
            std::thread::spawn(move || send.send((i, details(&name))));
        }
        drop(send);
        let deadline = Instant::now() + Duration::from_millis(1500);
        while let Ok((i, found)) = receive.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            if let Some((status, location)) = found {
                list[i].status = status;
                list[i].location = location;
            }
        }
        Ok(list)
    }

    fn capabilities(&self, printer: &str, driver: Option<&[u8]>) -> Result<Capabilities> {
        on_driver_thread(|| {
            let h = PrinterHandle::open(printer)?;
            let dm = h.devmode(driver)?;
            let ic = Dc(unsafe { CreateICW(&HSTRING::from("WINSPOOL"), &h.name, PCWSTR::null(), Some(dm.as_ptr())) });
            let device = ic.device();
            // Exact margins differ per paper; `margins` asks for the chosen one.
            let mut edge = device.margins();
            // SAFETY: printers use the first member of the union.
            let chosen = unsafe { dm.get().Anonymous1.Anonymous1 };
            if chosen.dmOrientation == DMORIENT_LANDSCAPE as i16 {
                edge.rotate_left(1);
            }
            let ids: Vec<u16> = capability(&h.name, Some(&dm), DC_PAPERS, 1);
            let labels = names(&capability::<u16>(&h.name, Some(&dm), DC_PAPERNAMES, 64), 64);
            let sizes: Vec<i32> = capability(&h.name, Some(&dm), DC_PAPERSIZE, 2);
            let papers: Vec<Paper> = ids
                .iter()
                .zip(labels)
                .zip(sizes.chunks_exact(2))
                .filter(|((_, n), s)| !n.is_empty() && s[0] > 0 && s[1] > 0)
                .map(|((id, name), s)| Paper {
                    id: id.to_string(),
                    name,
                    width: s[0] as f64 * 72.0 / 254.0,
                    height: s[1] as f64 * 72.0 / 254.0,
                    margins: edge,
                })
                .collect();
            let papers = if papers.is_empty() { papers::standard(12.0) } else { papers };
            let native = resolutions(&h.name, Some(&dm));
            let best = native.last().copied().unwrap_or(0).max(device.dpi.0 as u32);
            let mut dpis: Vec<u32> = [150, 300, 600, 1200].into_iter().filter(|d| *d < best).chain(native).chain([best]).collect();
            dpis.sort_unstable();
            dpis.dedup();
            let wanted = chosen.dmPaperSize as u16;
            Ok(Capabilities {
                default_paper: papers.iter().find(|p| p.id == wanted.to_string()).unwrap_or(&papers[0]).id.clone(),
                papers,
                bins: bins(&h.name, Some(&dm)),
                duplex: flag(&h.name, Some(&dm), DC_DUPLEX) == 1,
                color: flag(&h.name, Some(&dm), DC_COLORDEVICE) == 1,
                // Whatever the driver cannot do, `CopyPlan` does.
                collate: true,
                max_copies: MAX_COPIES,
                default_dpi: if best >= 300 { 300 } else { best },
                dpis,
            })
        })
    }

    fn margins(&self, printer: &str, media: &Media, driver: Option<&[u8]>) -> Result<Margins> {
        on_driver_thread(|| {
            let h = PrinterHandle::open(printer)?;
            let mut dm = h.devmode(driver)?;
            dm.set_media(media);
            let dm = h.validate(dm);
            let ic = Dc(unsafe { CreateICW(&HSTRING::from("WINSPOOL"), &h.name, PCWSTR::null(), Some(dm.as_ptr())) });
            if ic.0.is_invalid() {
                return Err(failed("The printer driver did not start."));
            }
            Ok(ic.device().margins())
        })
    }

    fn properties(&self, printer: &str, driver: Option<&[u8]>) -> Result<Option<Vec<u8>>> {
        // The dialog belongs to the window it was opened from, or it could end up behind it.
        // SAFETY: takes nothing and may return no window.
        let window = Some(unsafe { GetForegroundWindow() }.0 as isize).filter(|w| *w != 0);
        on_driver_thread(|| {
            let h = PrinterHandle::open(printer)?;
            let current = h.devmode(driver)?;
            let mut out = DevMode(Buffer::new(current.0.bytes().len()));
            match h.properties(window, Some(&mut out), Some(&current), DM_MODIFY | DM_PROMPT | DM_COPY) {
                r if r == IDOK.0 => Ok(Some(out.0.bytes().to_vec())),
                r if r < 0 => Err(failed("The printer's settings window could not be opened.")),
                _ => Ok(None),
            }
        })
    }

    fn print(&self, t: &Ticket, source: &dyn PrintSource, cancel: &AtomicBool) -> Result<()> {
        if source.sides() == 0 {
            return Err(Error::Invalid("There is nothing to print.".into()));
        }
        on_driver_thread(|| Job::start(t, source, cancel)?.run())
    }
}

struct Job<'a> {
    ticket: &'a Ticket,
    source: &'a dyn PrintSource,
    cancel: &'a AtomicBool,
    printer: PrinterHandle,
    plan: CopyPlan,
    dpi: Option<u32>,
    bins: Vec<Bin>,
    media: Media,
    dc: Dc,
}

impl<'a> Job<'a> {
    fn start(ticket: &'a Ticket, source: &'a dyn PrintSource, cancel: &'a AtomicBool) -> Result<Job<'a>> {
        let printer = PrinterHandle::open(&ticket.printer)?;
        let base = printer.devmode(ticket.driver.as_deref())?;
        let limit = flag(&printer.name, Some(&base), DC_COPIES).clamp(1, i16::MAX as i32) as u32;
        let collates = flag(&printer.name, Some(&base), DC_COLLATE) == 1;
        let plan = CopyPlan::new(source.sides(), ticket.copies, ticket.collate, ticket.duplex != Duplex::Off, limit, collates);
        let offered = resolutions(&printer.name, Some(&base));
        let mut job = Job {
            dpi: offered.iter().find(|d| **d >= ticket.dpi).or(offered.last()).copied(),
            bins: bins(&printer.name, Some(&base)),
            media: source.media(0),
            dc: Dc(HDC::default()),
            ticket,
            source,
            cancel,
            printer,
            plan,
        };
        let dm = job.devmode(&job.media)?;
        job.dc = Dc(unsafe { CreateDCW(&HSTRING::from("WINSPOOL"), &job.printer.name, PCWSTR::null(), Some(dm.as_ptr())) });
        if job.dc.0.is_invalid() {
            return Err(failed("The printer driver did not start."));
        }
        Ok(job)
    }

    fn devmode(&self, media: &Media) -> Result<DevMode> {
        let mut dm = self.printer.devmode(self.ticket.driver.as_deref())?;
        dm.set_media(media);
        dm.set_ticket(self.ticket, self.plan.driver_copies, self.dpi, &self.bins);
        Ok(self.printer.validate(dm))
    }

    fn run(mut self) -> Result<()> {
        let title = HSTRING::from(&self.ticket.job_name);
        let file = self.ticket.output.as_ref().map(|p| HSTRING::from(p.as_os_str()));
        let info = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(title.as_ptr()),
            lpszOutput: file.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
            ..Default::default()
        };
        if unsafe { StartDocW(self.dc.0, &info) } <= 0 {
            return Err(failed("The printer did not accept the document."));
        }
        let done = self.pages();
        if done.is_err() {
            // Throws away what has been spooled so far.
            unsafe { AbortDoc(self.dc.0) };
            return done;
        }
        if unsafe { EndDoc(self.dc.0) } <= 0 {
            return Err(failed("The printer did not finish the document."));
        }
        Ok(())
    }

    fn pages(&mut self) -> Result<()> {
        let total = self.plan.len();
        for i in 0..total {
            let side = self.plan.side(i);
            if let Some(side) = side {
                let media = self.source.media(side);
                if media != self.media {
                    let dm = self.devmode(&media)?;
                    if unsafe { ResetDCW(self.dc.0, dm.as_ptr()) }.is_invalid() {
                        return Err(failed("The printer could not change the paper."));
                    }
                    self.media = media;
                }
            }
            if unsafe { StartPage(self.dc.0) } <= 0 {
                return Err(failed("The printer could not start a page."));
            }
            if let Some(side) = side {
                self.draw(side)?;
            }
            if unsafe { EndPage(self.dc.0) } <= 0 {
                return Err(failed("The printer could not finish a page."));
            }
            self.source.progress(i + 1, total)?;
        }
        Ok(())
    }

    fn draw(&self, side: usize) -> Result<()> {
        let device = self.dc.device();
        // Pixels beyond the device's own resolution would only cost time.
        let dpi = (self.ticket.dpi as f64).min(device.dpi.0.max(device.dpi.1));
        // StartPage resets the DC on some systems, so set everything per page. The layout uses
        // sheet coordinates; GDI starts at the printable corner.
        unsafe {
            let _ = SetViewportOrgEx(self.dc.0, -device.offset.0, -device.offset.1, None);
            SetStretchBltMode(self.dc.0, HALFTONE);
            let _ = SetBrushOrgEx(self.dc.0, 0, 0, None);
        }
        let (width, height) = self.source.pixels(side, dpi);
        let rows = (BAND_PIXELS / width.max(1)).clamp(STRIP, height.max(STRIP));
        let mut y = 0;
        while y < height {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let n = rows.min(height - y);
            let rgb = self.source.band(side, dpi, y, n)?;
            let row = width as usize * 3;
            for (k, strip) in rgb.chunks(row * STRIP as usize).enumerate() {
                if strip.iter().any(|&b| b != 255) {
                    self.strip(strip, width, y + k as u32 * STRIP, dpi, &device)?;
                }
            }
            y += n;
        }
        Ok(())
    }

    fn strip(&self, rgb: &[u8], width: u32, top: u32, dpi: f64, device: &Device) -> Result<()> {
        let (row, rows) = (width as usize * 3, rgb.len() / (width as usize * 3));
        let stride = row.next_multiple_of(4);
        let mut bgr = vec![0u8; stride * rows];
        for (out, line) in bgr.chunks_exact_mut(stride).zip(rgb.chunks_exact(row)) {
            for (o, p) in out.chunks_exact_mut(3).zip(line.chunks_exact(3)) {
                o.copy_from_slice(&[p[2], p[1], p[0]]);
            }
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative: first row is the top one.
                biHeight: -(rows as i32),
                biPlanes: 1,
                biBitCount: 24,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // Both edges are rounded from the same formula, so neighbouring strips always meet.
        let to_y = |r: u32| (r as f64 * device.dpi.1 / dpi).round() as i32;
        let (y0, y1) = (to_y(top), to_y(top + rows as u32));
        let w = (width as f64 * device.dpi.0 / dpi).round() as i32;
        // SAFETY: the header describes exactly the buffer passed with it.
        let r = unsafe {
            StretchDIBits(
                self.dc.0, 0, y0, w, y1 - y0, 0, 0, width as i32, rows as i32,
                Some(bgr.as_ptr().cast()), &info, DIB_RGB_COLORS, SRCCOPY,
            )
        };
        if r == 0 || r == GDI_ERROR {
            return Err(failed("The printer did not accept a page image."));
        }
        Ok(())
    }
}
