use crate::ffi::{self, Api, Handle};
use crate::text::{PageText, TextRun, WebLink};
use parking_lot::Mutex;
use feiye_core::{Error, Result};
use std::collections::VecDeque;
use std::ffi::{c_int, c_ulong, c_void, CString};
use std::path::Path;
use std::sync::Arc;

/// Upper bound for one bitmap (about 256 MB of RGBA). Bigger output is rendered in tiles.
pub const MAX_PIXELS: usize = 64_000_000;
/// Parsed pages kept open per document.
const PAGE_CACHE: usize = 12;
/// PDFium cuts glyphs that straddle a bitmap edge, so tiles are drawn larger and cropped.
const BLEED: u32 = 16;

pub struct Engine {
    pub(crate) api: Api,
    pub(crate) lock: Mutex<()>,
}

impl Engine {
    /// Loads and initialises the engine. PDFium has process-wide state, so there is only ever one.
    pub fn load(library: &Path) -> Result<Arc<Engine>> {
        static ONE: Mutex<Option<Arc<Engine>>> = Mutex::new(None);
        let mut one = ONE.lock();
        if let Some(e) = &*one {
            return Ok(e.clone());
        }
        let api = Api::load(library)?;
        // SAFETY: first call into a freshly loaded library.
        unsafe { (api.FPDF_InitLibrary)() };
        Ok(one.insert(Arc::new(Engine { api, lock: Mutex::new(()) })).clone())
    }

    pub fn open(self: &Arc<Self>, bytes: Arc<Vec<u8>>, password: Option<&str>) -> Result<RenderDoc> {
        let pw = CString::new(password.unwrap_or("")).map_err(|_| Error::BadPassword)?;
        let _g = self.lock.lock();
        // SAFETY: `bytes` is owned by the RenderDoc and therefore outlives the handle.
        let doc = unsafe { (self.api.FPDF_LoadMemDocument64)(bytes.as_ptr().cast(), bytes.len(), pw.as_ptr()) };
        if doc.is_null() {
            return Err(match unsafe { (self.api.FPDF_GetLastError)() } {
                ffi::ERR_PASSWORD if password.is_some_and(|p| !p.is_empty()) => Error::BadPassword,
                ffi::ERR_PASSWORD => Error::PasswordRequired,
                ffi::ERR_SECURITY => Error::Unsupported("This file uses a security scheme that is not supported.".into()),
                _ => Error::Pdf("This file is not a PDF, or it is damaged beyond repair.".into()),
            });
        }
        let page_count = unsafe { (self.api.FPDF_GetPageCount)(doc) }.max(0) as usize;
        // PDFium only draws form fields through a form environment. It reads the struct as
        // `version` followed by callbacks; all-null callbacks mean "no interaction".
        let mut form_info: Box<[usize; 64]> = Box::new([0; 64]);
        form_info[0] = 1;
        let form = unsafe {
            if (self.api.FPDF_GetFormType)(doc) == 0 {
                std::ptr::null_mut()
            } else {
                let f = (self.api.FPDFDOC_InitFormFillEnvironment)(doc, form_info.as_mut_ptr().cast());
                if !f.is_null() {
                    (self.api.FPDF_RemoveFormFieldHighlight)(f);
                }
                f
            }
        };
        Ok(RenderDoc {
            engine: self.clone(),
            doc: Ptr(doc),
            form: Ptr(form),
            _form_info: form_info,
            _bytes: bytes,
            page_count,
            pages: Mutex::new(VecDeque::new()),
        })
    }
}

/// A PDFium handle. Only ever dereferenced while holding the engine lock.
#[derive(Clone, Copy)]
struct Ptr(Handle);
unsafe impl Send for Ptr {}
unsafe impl Sync for Ptr {}

struct CachedPage {
    index: usize,
    page: Ptr,
    text: Option<Arc<PageText>>,
}

/// Region of the full page bitmap, in output pixels from its top-left corner.
#[derive(Debug, Clone, Copy)]
pub struct Tile {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// Output pixels per point (1.0 = 72 dpi).
    pub scale: f64,
    /// Extra clockwise quarter turns on top of the page's own rotation.
    pub quarter_turns: u8,
    pub tile: Option<Tile>,
    /// Draw comments and form fields.
    pub annotations: bool,
    pub grayscale: bool,
    /// Use print-intent appearances and visibility.
    pub printing: bool,
    /// Leave unpainted areas transparent instead of white.
    pub transparent: bool,
    pub antialias: bool,
    /// Subpixel text for LCD screens.
    pub lcd_text: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            scale: 1.0,
            quarter_turns: 0,
            tile: None,
            annotations: true,
            grayscale: false,
            printing: false,
            transparent: false,
            antialias: true,
            lcd_text: false,
        }
    }
}

/// Tightly packed RGBA, top row first.
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// One immutable revision of a document, ready to draw.
pub struct RenderDoc {
    engine: Arc<Engine>,
    doc: Ptr,
    /// Form environment, null for documents without fields.
    form: Ptr,
    _form_info: Box<[usize; 64]>,
    _bytes: Arc<Vec<u8>>,
    page_count: usize,
    pages: Mutex<VecDeque<CachedPage>>,
}

impl Drop for RenderDoc {
    fn drop(&mut self) {
        let _g = self.engine.lock.lock();
        let api = &self.engine.api;
        // SAFETY: last owner; pages are closed before their document.
        unsafe {
            for p in self.pages.get_mut().drain(..) {
                close_page(api, self.form.0, p.page.0);
            }
            if !self.form.0.is_null() {
                (api.FPDFDOC_ExitFormFillEnvironment)(self.form.0);
            }
            (api.FPDF_CloseDocument)(self.doc.0);
        }
    }
}

unsafe fn close_page(api: &Api, form: Handle, page: Handle) {
    if !form.is_null() {
        (api.FORM_OnBeforeClosePage)(page, form);
    }
    (api.FPDF_ClosePage)(page);
}

impl RenderDoc {
    pub fn page_count(&self) -> usize {
        self.page_count
    }

    fn check(&self, page: usize) -> Result<()> {
        if page < self.page_count {
            Ok(())
        } else {
            Err(Error::NotFound(format!("There is no page {}", page + 1)))
        }
    }

    /// Displayed size in points, page rotation applied. Does not parse page content.
    pub fn page_size(&self, page: usize) -> Result<(f64, f64)> {
        self.check(page)?;
        let _g = self.engine.lock.lock();
        Ok(self.size_locked(page))
    }

    /// Sizes of all pages under a single lock.
    pub fn page_sizes(&self) -> Vec<(f64, f64)> {
        let _g = self.engine.lock.lock();
        (0..self.page_count).map(|i| self.size_locked(i)).collect()
    }

    fn size_locked(&self, page: usize) -> (f64, f64) {
        let mut s = ffi::SizeF::default();
        unsafe { (self.engine.api.FPDF_GetPageSizeByIndexF)(self.doc.0, page as c_int, &mut s) };
        if s.width > 0.0 && s.height > 0.0 {
            (s.width as f64, s.height as f64)
        } else {
            (612.0, 792.0)
        }
    }

    /// Runs `f` with an open page, under the engine lock.
    fn with_page<T>(&self, index: usize, f: impl FnOnce(&Api, &mut CachedPage) -> Result<T>) -> Result<T> {
        self.check(index)?;
        let _g = self.engine.lock.lock();
        let api = &self.engine.api;
        let mut pages = self.pages.lock();
        let entry = match pages.iter().position(|p| p.index == index) {
            Some(i) => pages.remove(i).unwrap(),
            None => {
                let page = unsafe { (api.FPDF_LoadPage)(self.doc.0, index as c_int) };
                if page.is_null() {
                    return Err(Error::Pdf(format!("Page {} is damaged and cannot be read.", index + 1)));
                }
                if !self.form.0.is_null() {
                    unsafe { (api.FORM_OnAfterLoadPage)(page, self.form.0) };
                }
                CachedPage { index, page: Ptr(page), text: None }
            }
        };
        pages.push_front(entry);
        while pages.len() > PAGE_CACHE {
            let old = pages.pop_back().unwrap();
            unsafe { close_page(api, self.form.0, old.page.0) };
        }
        f(api, &mut pages[0])
    }

    /// Full output size in pixels for these options.
    pub fn output_size(&self, page: usize, o: &RenderOptions) -> Result<(u32, u32)> {
        let (w, h) = self.page_size(page)?;
        let (w, h) = if o.quarter_turns % 2 == 1 { (h, w) } else { (w, h) };
        let px = |v: f64| (v * o.scale).round().clamp(1.0, 200_000.0) as u32;
        Ok((px(w), px(h)))
    }

    pub fn render(&self, page: usize, o: &RenderOptions) -> Result<Bitmap> {
        let (full_w, full_h) = self.output_size(page, o)?;
        let t = o.tile.unwrap_or(Tile { x: 0, y: 0, width: full_w, height: full_h });
        if t.width == 0 || t.height == 0 {
            return Err(Error::Invalid("Nothing to render.".into()));
        }
        if let Some(tile) = o.tile {
            let covers_page = tile.x <= 0 && tile.y <= 0 && tile.width >= full_w && tile.height >= full_h;
            if !covers_page {
                return self.render_tile(page, o, tile, (full_w, full_h));
            }
        }
        self.draw(page, o, t, (full_w, full_h))
    }

    fn render_tile(&self, page: usize, o: &RenderOptions, t: Tile, full: (u32, u32)) -> Result<Bitmap> {
        let b = BLEED as i32;
        let wide = Tile { x: t.x - b, y: t.y - b, width: t.width + 2 * BLEED, height: t.height + 2 * BLEED };
        let mut src = self.draw(page, o, wide, full)?;
        let (row, stride) = (t.width as usize * 4, wide.width as usize * 4);
        for y in 0..t.height as usize {
            let from = (y + BLEED as usize) * stride + BLEED as usize * 4;
            src.data.copy_within(from..from + row, y * row);
        }
        src.data.truncate(row * t.height as usize);
        Ok(Bitmap { width: t.width, height: t.height, data: src.data })
    }

    fn draw(&self, page: usize, o: &RenderOptions, t: Tile, (full_w, full_h): (u32, u32)) -> Result<Bitmap> {
        let pixels = t.width as usize * t.height as usize;
        if pixels > MAX_PIXELS {
            return Err(Error::Invalid("That resolution is too large to render in one piece.".into()));
        }
        let mut data = vec![0u8; pixels * 4];
        self.with_page(page, |api, p| {
            let mut flags = ffi::REVERSE_BYTE_ORDER;
            for (on, flag) in [
                (o.annotations, ffi::ANNOT),
                (o.grayscale, ffi::GRAYSCALE),
                (o.printing, ffi::PRINTING),
                (o.lcd_text, ffi::LCD_TEXT),
                (!o.antialias, ffi::NO_SMOOTH_TEXT | ffi::NO_SMOOTH_IMAGE | ffi::NO_SMOOTH_PATH),
            ] {
                if on {
                    flags |= flag;
                }
            }
            // SAFETY: `data` is width*4 stride and outlives the bitmap handle.
            unsafe {
                let bmp = (api.FPDFBitmap_CreateEx)(
                    t.width as c_int,
                    t.height as c_int,
                    ffi::BITMAP_BGRA,
                    data.as_mut_ptr().cast(),
                    t.width as c_int * 4,
                );
                if bmp.is_null() {
                    return Err(Error::Pdf("Not enough memory to render this page.".into()));
                }
                if !o.transparent {
                    (api.FPDFBitmap_FillRect)(bmp, 0, 0, t.width as c_int, t.height as c_int, 0xFFFF_FFFF);
                }
                (api.FPDF_RenderPageBitmap)(
                    bmp,
                    p.page.0,
                    -t.x,
                    -t.y,
                    full_w as c_int,
                    full_h as c_int,
                    (o.quarter_turns % 4) as c_int,
                    flags,
                );
                if o.annotations && !self.form.0.is_null() {
                    (api.FPDF_FFLDraw)(
                        self.form.0,
                        bmp,
                        p.page.0,
                        -t.x,
                        -t.y,
                        full_w as c_int,
                        full_h as c_int,
                        (o.quarter_turns % 4) as c_int,
                        flags,
                    );
                }
                (api.FPDFBitmap_Destroy)(bmp);
            }
            Ok(())
        })?;
        Ok(Bitmap { width: t.width, height: t.height, data })
    }

    /// Characters and their boxes, cached with the page.
    pub fn text(&self, page: usize) -> Result<Arc<PageText>> {
        self.with_page(page, |api, p| {
            if p.text.is_none() {
                p.text = Some(Arc::new(PageText::extract(api, p.page.0)));
            }
            Ok(p.text.clone().unwrap())
        })
    }

    /// Text with font, size and colour, for export.
    pub fn text_runs(&self, page: usize) -> Result<Vec<TextRun>> {
        self.with_page(page, |api, p| Ok(TextRun::extract(api, p.page.0)))
    }

    /// URLs written as plain text on the page.
    pub fn web_links(&self, page: usize) -> Result<Vec<WebLink>> {
        self.with_page(page, |api, p| Ok(WebLink::extract(api, p.page.0)))
    }

    /// Re-serialises the file through PDFium: repairs damage and strips encryption.
    pub fn plain_copy(&self) -> Result<Vec<u8>> {
        #[repr(C)]
        struct Sink {
            head: ffi::FileWrite,
            out: Vec<u8>,
        }
        unsafe extern "C" fn write(this: *mut ffi::FileWrite, data: *const c_void, len: c_ulong) -> c_int {
            let sink = &mut *this.cast::<Sink>();
            sink.out.extend_from_slice(std::slice::from_raw_parts(data.cast(), len as usize));
            1
        }
        let _g = self.engine.lock.lock();
        let mut sink = Sink { head: ffi::FileWrite { version: 1, write }, out: Vec::new() };
        // SAFETY: `head` is the first field, so PDFium's pointer is also a valid `Sink`.
        let ok = unsafe {
            (self.engine.api.FPDF_SaveAsCopy)(self.doc.0, (&mut sink as *mut Sink).cast(), ffi::SAVE_REMOVE_SECURITY)
        };
        if ok == 0 || sink.out.is_empty() {
            return Err(Error::Pdf("The document could not be repaired.".into()));
        }
        Ok(sink.out)
    }
}
