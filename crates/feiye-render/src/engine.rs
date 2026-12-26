use crate::ahead::Queue;
use crate::ffi::{self, Api, Handle};
use crate::index::{Index, PackedText, Slot};
use crate::pool::{self, Lease, Pool};
use crate::shelf::{Found, Key, Look, Packed, Shelf};
use crate::text::{PageText, TextRun, WebLink};
use parking_lot::Mutex;
use feiye_core::{Error, Result};
use std::collections::VecDeque;
use std::ffi::{c_int, c_ulong, c_void, CString};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// Upper bound for one bitmap (about 256 MB of RGBA). Bigger output is rendered in tiles.
pub const MAX_PIXELS: usize = 64_000_000;
/// Bigger pictures are neither kept nor drawn ahead.
const KEEP_PIXELS: usize = 16_000_000;
/// Parsed pages kept open per document and engine.
const PAGE_CACHE: usize = 6;
/// PDFium cuts glyphs that straddle a bitmap edge, so tiles are drawn larger and cropped.
const BLEED: u32 = 16;
/// Memory for pictures drawn ahead of a job that has not asked for them yet.
const BUFFER: usize = 128 << 20;

pub struct Engine {
    pub(crate) pool: Pool,
    pub(crate) queue: Queue,
    pub(crate) shelf: Shelf,
    families: AtomicU64,
}

impl Engine {
    /// Loads and initialises the engine. PDFium has process-wide state, so there is only ever one
    /// of these. More copies of the library join it moments later, see [`crate::pool`].
    pub fn load(library: &Path) -> Result<Arc<Engine>> {
        static ONE: Mutex<Option<Arc<Engine>>> = Mutex::new(None);
        let mut one = ONE.lock();
        if let Some(e) = &*one {
            return Ok(e.clone());
        }
        let engine = Arc::new(Engine {
            pool: Pool::new(Api::load(library)?),
            queue: Queue::default(),
            shelf: Shelf::default(),
            families: AtomicU64::new(1),
        });
        let extra = std::thread::available_parallelism().map_or(1, |n| n.get()).min(pool::MAX) - 1;
        let (e, path) = (engine.clone(), library.to_path_buf());
        std::thread::spawn(move || {
            pool::copies(&path, extra, |i, copy| {
                if let Ok(api) = Api::load(copy) {
                    e.pool.add(i, api);
                    let e = e.clone();
                    std::thread::spawn(move || crate::ahead::work(&e));
                }
            })
        });
        Ok(one.insert(engine).clone())
    }

    pub fn open(self: &Arc<Self>, bytes: Arc<Vec<u8>>, password: Option<&str>) -> Result<RenderDoc> {
        let family = Arc::new(Family { engine: self.clone(), id: self.families.fetch_add(1, Ordering::Relaxed) });
        self.open_as(bytes, password, family, 0, Box::new(|_| 0), None)
    }

    /// The next revision of a document. Pages with the same `look` as in an earlier revision use
    /// the pictures drawn then, and an unchanged `text` keeps what was read already.
    pub fn open_next(
        self: &Arc<Self>,
        bytes: Arc<Vec<u8>>,
        before: &RenderDoc,
        text: u64,
        look: impl Fn(usize) -> u64 + Send + Sync + 'static,
    ) -> Result<RenderDoc> {
        let old = &before.0;
        let index = (old.text == text).then(|| old.index.clone());
        let doc = self.open_as(bytes, None, old.family.clone(), text, Box::new(look), index)?;
        if old.reader.load(Ordering::Relaxed) {
            doc.prepare();
        }
        Ok(doc)
    }

    fn open_as(
        self: &Arc<Self>,
        bytes: Arc<Vec<u8>>,
        password: Option<&str>,
        family: Arc<Family>,
        text: u64,
        look: Box<dyn Fn(usize) -> u64 + Send + Sync>,
        index: Option<Arc<Index>>,
    ) -> Result<RenderDoc> {
        let password = CString::new(password.unwrap_or("")).map_err(|_| Error::BadPassword)?;
        let lease = self.pool.take(|_| 0);
        let seat = Seat::open(&lease.core.api, &bytes, &password)?;
        let page_count = unsafe { (lease.core.api.FPDF_GetPageCount)(seat.doc.0) }.max(0) as usize;
        let inner = Inner {
            engine: self.clone(),
            family,
            text,
            look,
            bytes,
            password,
            page_count,
            seats: Default::default(),
            sizes: OnceLock::new(),
            index: index.filter(|i| i.pages.len() == page_count).unwrap_or_else(|| Arc::new(Index::new(page_count))),
            recent: Default::default(),
            tracks: Default::default(),
            reader: AtomicBool::new(false),
            closed: AtomicBool::new(false),
        };
        *inner.seats[lease.index].lock() = Some(seat);
        let inner = Arc::new(inner);
        self.queue.opened(&inner);
        Ok(RenderDoc(inner))
    }
}

/// All revisions of one document. Their pictures go when the last of them does.
struct Family {
    engine: Arc<Engine>,
    id: u64,
}
impl Drop for Family {
    fn drop(&mut self) {
        self.engine.shelf.forget(self.id);
    }
}

/// A PDFium handle. Only ever dereferenced while holding the engine it came from.
#[derive(Clone, Copy)]
struct Ptr(Handle);
unsafe impl Send for Ptr {}
unsafe impl Sync for Ptr {}

struct CachedPage {
    index: usize,
    page: Ptr,
}

/// A document as one engine has it open.
pub(crate) struct Seat {
    doc: Ptr,
    /// Form environment, null for documents without fields.
    form: Ptr,
    _form_info: Box<[usize; 64]>,
    pages: VecDeque<CachedPage>,
    _bytes: Arc<Vec<u8>>,
}

impl Seat {
    fn open(api: &Api, bytes: &Arc<Vec<u8>>, password: &CString) -> Result<Seat> {
        // SAFETY: `bytes` is owned by the seat and therefore outlives the handle.
        let doc = unsafe { (api.FPDF_LoadMemDocument64)(bytes.as_ptr().cast(), bytes.len(), password.as_ptr()) };
        if doc.is_null() {
            return Err(match unsafe { (api.FPDF_GetLastError)() } {
                ffi::ERR_PASSWORD if !password.is_empty() => Error::BadPassword,
                ffi::ERR_PASSWORD => Error::PasswordRequired,
                ffi::ERR_SECURITY => Error::Unsupported("This file uses a security scheme that is not supported.".into()),
                _ => Error::Pdf("This file is not a PDF, or it is damaged beyond repair.".into()),
            });
        }
        // PDFium only draws form fields through a form environment. It reads the struct as
        // `version` followed by callbacks; all-null callbacks mean "no interaction".
        let mut form_info: Box<[usize; 64]> = Box::new([0; 64]);
        form_info[0] = 1;
        let form = unsafe {
            if (api.FPDF_GetFormType)(doc) == 0 {
                std::ptr::null_mut()
            } else {
                let f = (api.FPDFDOC_InitFormFillEnvironment)(doc, form_info.as_mut_ptr().cast());
                if !f.is_null() {
                    (api.FPDF_RemoveFormFieldHighlight)(f);
                }
                f
            }
        };
        Ok(Seat { doc: Ptr(doc), form: Ptr(form), _form_info: form_info, pages: VecDeque::new(), _bytes: bytes.clone() })
    }

    fn load(&self, api: &Api, index: usize) -> Result<CachedPage> {
        // SAFETY: the caller holds the engine this document is open in.
        let page = unsafe { (api.FPDF_LoadPage)(self.doc.0, index as c_int) };
        if page.is_null() {
            return Err(Error::Pdf(format!("Page {} is damaged and cannot be read.", index + 1)));
        }
        if !self.form.0.is_null() {
            unsafe { (api.FORM_OnAfterLoadPage)(page, self.form.0) };
        }
        Ok(CachedPage { index, page: Ptr(page) })
    }
    fn unload(&self, api: &Api, p: CachedPage) {
        unsafe {
            if !self.form.0.is_null() {
                (api.FORM_OnBeforeClosePage)(p.page.0, self.form.0);
            }
            (api.FPDF_ClosePage)(p.page.0);
        }
    }

    /// Frees everything. Only the engine that opened the document can.
    pub(crate) fn close(mut self, api: &Api) {
        // SAFETY: last owner; pages are closed before their document.
        while let Some(p) = self.pages.pop_back() {
            self.unload(api, p);
        }
        unsafe {
            if !self.form.0.is_null() {
                (api.FPDFDOC_ExitFormFillEnvironment)(self.form.0);
            }
            (api.FPDF_CloseDocument)(self.doc.0);
        }
    }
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

/// Where a reader is, for one size of pictures.
struct Track {
    look: Look,
    page: usize,
    /// Pages turned forwards (positive) or backwards in a row.
    streak: isize,
}

pub(crate) struct Inner {
    pub engine: Arc<Engine>,
    family: Arc<Family>,
    text: u64,
    /// What a page looks like, as a number.
    look: Box<dyn Fn(usize) -> u64 + Send + Sync>,
    bytes: Arc<Vec<u8>>,
    password: CString,
    page_count: usize,
    seats: [Mutex<Option<Seat>>; pool::MAX],
    sizes: OnceLock<Vec<(f64, f64)>>,
    pub index: Arc<Index>,
    /// Text in use, unpacked.
    recent: Mutex<VecDeque<(usize, Arc<PageText>)>>,
    tracks: Mutex<VecDeque<Track>>,
    /// Somebody reads this document, so pictures are worth keeping.
    reader: AtomicBool,
    pub closed: AtomicBool,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let e = &self.engine;
        for (i, seat) in self.seats.iter_mut().enumerate() {
            if let Some(seat) = seat.get_mut().take() {
                e.pool.core(i).unwrap().trash.lock().push(seat);
                if e.pool.len() > 1 {
                    e.queue.sweep(i);
                } else {
                    sweep(&e.pool.take_exactly(i));
                }
            }
        }
    }
}

/// Closes documents nobody uses any more.
pub(crate) fn sweep(lease: &Lease) {
    let old = std::mem::take(&mut *lease.core.trash.lock());
    old.into_iter().for_each(|s| s.close(&lease.core.api));
}

/// One immutable revision of a document, ready to draw.
pub struct RenderDoc(pub(crate) Arc<Inner>);

impl Drop for RenderDoc {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::Relaxed);
    }
}

/// Pages that may be next. While nobody is leafing through they wait until the page asked for is
/// done, as drawing side by side slows every one of them a little.
struct Guesses<'a>(&'a Arc<Inner>, Vec<(usize, RenderOptions)>);
impl Drop for Guesses<'_> {
    fn drop(&mut self) {
        self.0.engine.queue.draw(self.0, std::mem::take(&mut self.1));
    }
}

impl Inner {
    fn check(&self, page: usize) -> Result<()> {
        if page < self.page_count {
            Ok(())
        } else {
            Err(Error::NotFound(format!("There is no page {}", page + 1)))
        }
    }

    /// Prefers an engine that has the page parsed, then one that has the document open.
    pub fn rank(&self, page: usize) -> impl Fn(usize) -> u8 {
        let mut ranks = [0; pool::MAX];
        for (r, seat) in ranks.iter_mut().zip(&self.seats) {
            if let Some(s) = seat.try_lock() {
                *r = s.as_ref().map_or(0, |s| if s.pages.iter().any(|p| p.index == page) { 2 } else { 1 });
            }
        }
        move |i| ranks[i]
    }

    fn with_seat<T>(&self, lease: &Lease, f: impl FnOnce(&Api, &mut Seat) -> Result<T>) -> Result<T> {
        let api = &lease.core.api;
        let mut seat = self.seats[lease.index].lock();
        if seat.is_none() {
            *seat = Some(Seat::open(api, &self.bytes, &self.password)?);
        }
        f(api, seat.as_mut().unwrap())
    }

    /// Runs `f` with an open page.
    fn with_page<T>(&self, lease: &Lease, index: usize, f: impl FnOnce(&Api, Handle, Handle) -> Result<T>) -> Result<T> {
        self.check(index)?;
        self.with_seat(lease, |api, seat| {
            let entry = match seat.pages.iter().position(|p| p.index == index) {
                Some(i) => seat.pages.remove(i).unwrap(),
                None => seat.load(api, index)?,
            };
            seat.pages.push_front(entry);
            while seat.pages.len() > (PAGE_CACHE / self.engine.pool.len()).max(2) {
                let old = seat.pages.pop_back().unwrap();
                seat.unload(api, old);
            }
            f(api, seat.pages[0].page.0, seat.form.0)
        })
    }

    /// One engine keeps the document open, the others open it again when there is work.
    pub fn rest(&self, lease: &Lease) {
        let kept = self.seats[..lease.index].iter().any(|s| s.lock().is_some());
        if !kept {
            return;
        }
        if let Some(s) = self.seats[lease.index].lock().take() {
            s.close(&lease.core.api);
        }
    }

    /// Text of a page. Passing through must not push out the pages being read.
    fn extract(&self, lease: &Lease, index: usize) -> Result<PageText> {
        self.with_seat(lease, |api, seat| {
            if let Some(p) = seat.pages.iter().find(|p| p.index == index) {
                return Ok(PageText::extract(api, p.page.0));
            }
            let p = seat.load(api, index)?;
            let t = PageText::extract(api, p.page.0);
            seat.unload(api, p);
            Ok(t)
        })
    }

    pub fn slot(&self, lease: Option<&Lease>, page: usize) -> &Slot {
        self.index.pages[page].get_or_init(|| {
            let t = match lease {
                Some(l) => self.extract(l, page),
                None => self.extract(&self.engine.pool.take(self.rank(page)), page),
            };
            t.map_or(Slot::Broken, |t| self.index.keep(&t))
        })
    }

    fn sizes(&self) -> &[(f64, f64)] {
        self.sizes.get_or_init(|| {
            let lease = self.engine.pool.take(self.rank(0));
            let mut out = Vec::with_capacity(self.page_count);
            let _ = self.with_seat(&lease, |api, seat| {
                out.extend((0..self.page_count).map(|i| size_of(api, seat, i)));
                Ok(())
            });
            out.resize(self.page_count, (612.0, 792.0));
            out
        })
    }

    fn page_size(&self, page: usize) -> Result<(f64, f64)> {
        self.check(page)?;
        if let Some(s) = self.sizes.get() {
            return Ok(s[page]);
        }
        let lease = self.engine.pool.take(self.rank(page));
        self.with_seat(&lease, |api, seat| Ok(size_of(api, seat, page)))
    }

    fn output_size(&self, page: usize, o: &RenderOptions) -> Result<(u32, u32)> {
        let (w, h) = self.page_size(page)?;
        let (w, h) = if o.quarter_turns % 2 == 1 { (h, w) } else { (w, h) };
        let px = |v: f64| (v * o.scale).round().clamp(1.0, 200_000.0) as u32;
        Ok((px(w), px(h)))
    }

    fn key(&self, page: usize, o: &RenderOptions) -> Key {
        Key { family: self.family.id, state: (self.look)(page), page, look: Look::of(o) }
    }

    /// Draws ahead of time, unless somebody already has.
    pub fn draw_ahead(&self, page: usize, o: &RenderOptions) {
        if self.closed.load(Ordering::Relaxed) || self.engine.shelf.has(&self.key(page, o)) {
            return;
        }
        let Ok(full) = self.output_size(page, o) else { return };
        // The engine comes first: whoever finds the picture claimed must not wait for one.
        let lease = self.engine.pool.take_quietly(self.rank(page));
        let Some(claim) = self.engine.shelf.claim(self.key(page, o)) else { return };
        if let Ok((w, h, data)) = self.draw(&lease, page, o, full, 0) {
            drop(lease);
            let reader = self.reader.load(Ordering::Relaxed);
            claim.hand_in(Arc::new(if reader { Packed::new(w, h, &data) } else { Packed::raw(w, h, data) }));
        }
    }

    /// Guesses what comes next from what was asked before.
    fn look_ahead(self: &Arc<Self>, page: usize, o: &RenderOptions, full: (u32, u32), pixels: usize) -> Guesses<'_> {
        let none = Guesses(self, Vec::new());
        let e = &self.engine;
        if e.pool.len() < 2 || pixels > KEEP_PIXELS {
            return none;
        }
        // Only whole pages: where a part of a page goes next is anybody's guess.
        if o.tile.is_some_and(|t| t.x != 0 || t.y != 0 || t.width.abs_diff(full.0) > 1 || t.height.abs_diff(full.1) > 1) {
            return none;
        }
        let reader = self.reader.load(Ordering::Relaxed);
        let streak = {
            let look = Look::of(&RenderOptions { tile: None, ..o.clone() });
            let mut tracks = self.tracks.lock();
            let old = tracks.iter().position(|t| t.look == look).and_then(|i| tracks.remove(i));
            let streak = match old {
                Some(t) if page == t.page + 1 => t.streak.max(0) + 1,
                Some(t) if page + 1 == t.page => t.streak.min(0) - 1,
                Some(t) if page == t.page => t.streak,
                _ => 0,
            };
            tracks.push_front(Track { look, page, streak });
            tracks.truncate(4);
            streak
        };
        if streak == 0 && !reader {
            return none;
        }
        let room = (BUFFER / (pixels * 4)).max(1);
        let far = if pixels < 200_000 { 24 } else if reader { 4 } else { e.pool.len() * 2 }.min(room) as isize;
        let steps: Vec<isize> = match streak {
            0 => vec![1, -1, 2],
            s if reader => (1..=far).map(|n| n * s.signum()).chain([-s.signum()]).collect(),
            s => (1..=far).map(|n| n * s.signum()).collect(),
        };
        let wanted: Vec<(usize, RenderOptions)> = steps
            .into_iter()
            .filter_map(|s| page.checked_add_signed(s).filter(|p| *p < self.page_count))
            // A tile is cut to the size of its page.
            .filter(|p| o.tile.is_none() || self.output_size(*p, o).is_ok_and(|f| f == full))
            .filter(|p| !e.shelf.has(&self.key(*p, o)))
            .map(|p| (p, o.clone()))
            .collect();
        if streak != 0 {
            e.queue.draw(self, wanted);
            return none;
        }
        Guesses(self, wanted)
    }

    /// Checks a request and prepares for the next one. Returns the full page size and whether
    /// the picture is small enough to keep.
    fn ask(self: &Arc<Self>, page: usize, o: &RenderOptions) -> Result<((u32, u32), bool, Guesses<'_>)> {
        let full = self.output_size(page, o)?;
        let (w, h) = o.tile.map_or(full, |t| (t.width, t.height));
        if w == 0 || h == 0 {
            return Err(Error::Invalid("Nothing to render.".into()));
        }
        let pixels = w as usize * h as usize;
        self.engine.queue.note_use();
        let guesses = self.look_ahead(page, o, full, pixels);
        Ok((full, pixels <= KEEP_PIXELS, guesses))
    }

    /// Size and pixels, after `head` bytes left free for the caller.
    fn picture(self: &Arc<Self>, page: usize, o: &RenderOptions, head: usize) -> Result<(u32, u32, Vec<u8>)> {
        let (full, keep, _guesses) = self.ask(page, o)?;
        let shelf = &self.engine.shelf;
        let direct = || self.draw(&self.engine.pool.take(self.rank(page)), page, o, full, head);
        if !keep {
            return direct();
        }
        if !self.reader.load(Ordering::Relaxed) {
            return match shelf.take(&self.key(page, o)) {
                Some(p) => Ok(Packed::into_pixels(p, head)),
                None => direct(),
            };
        }
        match shelf.find(self.key(page, o)) {
            Found::Picture(p) => Ok(Packed::into_pixels(p, head)),
            Found::Missing(claim) => {
                let (w, h, data) = direct()?;
                claim.hand_in(Arc::new(Packed::new(w, h, &data[head..])));
                Ok((w, h, data))
            }
        }
    }

    /// The picture as it is kept, without unpacking it here.
    fn packed(self: &Arc<Self>, page: usize, o: &RenderOptions) -> Result<Arc<Packed>> {
        let (full, keep, _guesses) = self.ask(page, o)?;
        let direct = || {
            let (w, h, data) = self.draw(&self.engine.pool.take(self.rank(page)), page, o, full, 0)?;
            Ok(Arc::new(Packed::new(w, h, &data)))
        };
        if !keep {
            return direct();
        }
        match self.engine.shelf.find(self.key(page, o)) {
            Found::Picture(p) => Ok(p),
            Found::Missing(claim) => {
                let p = direct()?;
                claim.hand_in(p.clone());
                Ok(p)
            }
        }
    }

    fn draw(&self, lease: &Lease, page: usize, o: &RenderOptions, full: (u32, u32), head: usize) -> Result<(u32, u32, Vec<u8>)> {
        let t = o.tile.unwrap_or(Tile { x: 0, y: 0, width: full.0, height: full.1 });
        let covers = t.x <= 0 && t.y <= 0 && t.width >= full.0 && t.height >= full.1;
        if covers {
            return Ok((t.width, t.height, self.draw_exactly(lease, page, o, t, full, head)?));
        }
        let b = BLEED as i32;
        let wide = Tile { x: t.x - b, y: t.y - b, width: t.width + 2 * BLEED, height: t.height + 2 * BLEED };
        let mut data = self.draw_exactly(lease, page, o, wide, full, head)?;
        let (row, stride) = (t.width as usize * 4, wide.width as usize * 4);
        for y in 0..t.height as usize {
            let from = head + (y + BLEED as usize) * stride + BLEED as usize * 4;
            data.copy_within(from..from + row, head + y * row);
        }
        data.truncate(head + row * t.height as usize);
        Ok((t.width, t.height, data))
    }

    fn draw_exactly(&self, lease: &Lease, page: usize, o: &RenderOptions, t: Tile, (full_w, full_h): (u32, u32), head: usize) -> Result<Vec<u8>> {
        let pixels = t.width as usize * t.height as usize;
        if pixels > MAX_PIXELS {
            return Err(Error::Invalid("That resolution is too large to render in one piece.".into()));
        }
        let mut data = vec![0u8; head + pixels * 4];
        self.with_page(lease, page, |api, handle, form| {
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
                    data[head..].as_mut_ptr().cast(),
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
                    handle,
                    -t.x,
                    -t.y,
                    full_w as c_int,
                    full_h as c_int,
                    (o.quarter_turns % 4) as c_int,
                    flags,
                );
                if o.annotations && !form.is_null() {
                    (api.FPDF_FFLDraw)(
                        form,
                        bmp,
                        handle,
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
        Ok(data)
    }
}

fn size_of(api: &Api, seat: &Seat, page: usize) -> (f64, f64) {
    let mut s = ffi::SizeF::default();
    // SAFETY: the caller holds the engine this document is open in.
    unsafe { (api.FPDF_GetPageSizeByIndexF)(seat.doc.0, page as c_int, &mut s) };
    if s.width > 0.0 && s.height > 0.0 {
        (s.width as f64, s.height as f64)
    } else {
        (612.0, 792.0)
    }
}

impl RenderDoc {
    pub fn page_count(&self) -> usize {
        self.0.page_count
    }

    /// Somebody is going to read this: keep pictures of its pages, draw the next ones ahead and
    /// read the text while nothing else is going on, so that searching finds it ready.
    pub fn prepare(&self) {
        self.0.reader.store(true, Ordering::Relaxed);
        if self.0.engine.pool.len() > 1 || std::thread::available_parallelism().is_ok_and(|n| n.get() > 1) {
            self.0.engine.queue.read(&self.0);
        }
    }

    /// Displayed size in points, page rotation applied. Does not parse page content.
    pub fn page_size(&self, page: usize) -> Result<(f64, f64)> {
        self.0.page_size(page)
    }

    /// Sizes of all pages.
    pub fn page_sizes(&self) -> Vec<(f64, f64)> {
        self.0.sizes().to_vec()
    }

    /// Full output size in pixels for these options.
    pub fn output_size(&self, page: usize, o: &RenderOptions) -> Result<(u32, u32)> {
        self.0.output_size(page, o)
    }

    pub fn render(&self, page: usize, o: &RenderOptions) -> Result<Bitmap> {
        let (width, height, data) = self.0.picture(page, o, 0)?;
        Ok(Bitmap { width, height, data })
    }

    /// The same as one block: little-endian `u32 width, u32 height`, then RGBA rows.
    pub fn render_block(&self, page: usize, o: &RenderOptions) -> Result<Vec<u8>> {
        let (width, height, mut data) = self.0.picture(page, o, 8)?;
        data[..4].copy_from_slice(&width.to_le_bytes());
        data[4..8].copy_from_slice(&height.to_le_bytes());
        Ok(data)
    }

    /// The same picture packed without loss: `u32 width, u32 height`, then blocks of runs and pixels.
    /// A page of text is a tenth of the size, which matters on the way to the screen.
    pub fn render_packed(&self, page: usize, o: &RenderOptions) -> Result<Vec<u8>> {
        Ok(self.0.packed(page, o)?.block())
    }

    /// Characters and their boxes.
    pub fn text(&self, page: usize) -> Result<Arc<PageText>> {
        let d = &self.0;
        d.check(page)?;
        d.engine.queue.note_use();
        if let Some(t) = d.recent.lock().iter().find(|t| t.0 == page) {
            return Ok(t.1.clone());
        }
        let t = Arc::new(match d.slot(None, page) {
            Slot::Text(t) => t.unpack(),
            _ => d.extract(&d.engine.pool.take(d.rank(page)), page)?,
        });
        let mut recent = d.recent.lock();
        recent.push_front((page, t.clone()));
        recent.truncate(4);
        Ok(t)
    }

    /// Reads the text of these pages on all engines at once.
    pub(crate) fn read_pages(&self, pages: std::ops::Range<usize>) {
        let d = &self.0;
        d.engine.queue.note_use();
        let missing: Vec<usize> = pages.filter(|p| d.index.pages[*p].get().is_none()).collect();
        let next = AtomicUsize::new(0);
        let read = || {
            while let Some(p) = missing.get(next.fetch_add(1, Ordering::Relaxed)) {
                d.slot(None, *p);
            }
        };
        let helpers = d.engine.pool.len().min(missing.len()).saturating_sub(1);
        std::thread::scope(|s| {
            (0..helpers).for_each(|_| drop(s.spawn(read)));
            read();
        });
    }

    pub(crate) fn packed_text(&self, page: usize) -> Option<&PackedText> {
        match self.0.slot(None, page) {
            Slot::Text(t) => Some(t),
            _ => None,
        }
    }

    fn with_page<T>(&self, page: usize, f: impl FnOnce(&Api, Handle) -> T) -> Result<T> {
        self.0.check(page)?;
        self.0.with_page(&self.0.engine.pool.take(self.0.rank(page)), page, |api, p, _| Ok(f(api, p)))
    }

    /// Text with font, size and colour, for export.
    pub fn text_runs(&self, page: usize) -> Result<Vec<TextRun>> {
        self.with_page(page, TextRun::extract)
    }

    /// URLs written as plain text on the page.
    pub fn web_links(&self, page: usize) -> Result<Vec<WebLink>> {
        self.with_page(page, WebLink::extract)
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
        let d = &self.0;
        let mut sink = Sink { head: ffi::FileWrite { version: 1, write }, out: Vec::new() };
        d.with_seat(&d.engine.pool.take(d.rank(0)), |api, seat| {
            // SAFETY: `head` is the first field, so PDFium's pointer is also a valid `Sink`.
            let ok = unsafe { (api.FPDF_SaveAsCopy)(seat.doc.0, (&mut sink as *mut Sink).cast(), ffi::SAVE_REMOVE_SECURITY) };
            if ok == 0 {
                return Err(Error::Pdf("The document could not be repaired.".into()));
            }
            Ok(())
        })?;
        if sink.out.is_empty() {
            return Err(Error::Pdf("The document could not be repaired.".into()));
        }
        Ok(sink.out)
    }
}
