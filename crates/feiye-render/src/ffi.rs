//! The slice of PDFium's C API this app uses, loaded at runtime so the binary has no
//! link-time dependency and each OS just ships its own library file.
#![allow(non_snake_case, non_camel_case_types)]

use libloading::Library;
use feiye_core::{Error, Result};
use std::ffi::{c_char, c_double, c_float, c_int, c_uint, c_ulong, c_ushort, c_void};
use std::path::Path;

pub type Handle = *mut c_void;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct RectF {
    pub left: c_float,
    pub top: c_float,
    pub right: c_float,
    pub bottom: c_float,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct SizeF {
    pub width: c_float,
    pub height: c_float,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct MatrixF {
    pub a: c_float,
    pub b: c_float,
    pub c: c_float,
    pub d: c_float,
    pub e: c_float,
    pub f: c_float,
}
#[repr(C)]
pub struct FileWrite {
    pub version: c_int,
    pub write: unsafe extern "C" fn(*mut FileWrite, *const c_void, c_ulong) -> c_int,
}

pub const ANNOT: c_int = 0x01;
pub const LCD_TEXT: c_int = 0x02;
pub const GRAYSCALE: c_int = 0x08;
pub const REVERSE_BYTE_ORDER: c_int = 0x10;
pub const PRINTING: c_int = 0x800;
pub const NO_SMOOTH_TEXT: c_int = 0x1000;
pub const NO_SMOOTH_IMAGE: c_int = 0x2000;
pub const NO_SMOOTH_PATH: c_int = 0x4000;
pub const BITMAP_BGRA: c_int = 4;
pub const SAVE_REMOVE_SECURITY: c_ulong = 1 << 2;
pub const ERR_PASSWORD: c_ulong = 4;
pub const ERR_SECURITY: c_ulong = 5;

macro_rules! api {
    ($($name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        pub struct Api {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
            _lib: Library,
        }
        impl Api {
            pub fn load(path: &Path) -> Result<Api> {
                // SAFETY: the library is the PDFium build shipped with the app and the
                // signatures below are transcribed from its public headers.
                unsafe {
                    let lib = Library::new(path)
                        .map_err(|e| Error::Unsupported(format!("Could not load the PDF engine from {}: {e}", path.display())))?;
                    Ok(Api {
                        $($name: *lib.get(stringify!($name)).map_err(|e| Error::Unsupported(format!("PDF engine is missing {}: {e}", stringify!($name))))?,)*
                        _lib: lib,
                    })
                }
            }
        }
    };
}

api! {
    FPDF_InitLibrary();
    FPDF_GetLastError() -> c_ulong;
    FPDF_LoadMemDocument64(*const c_void, usize, *const c_char) -> Handle;
    FPDF_CloseDocument(Handle);
    FPDF_SaveAsCopy(Handle, *mut FileWrite, c_ulong) -> c_int;
    FPDF_GetPageCount(Handle) -> c_int;
    FPDF_GetPageSizeByIndexF(Handle, c_int, *mut SizeF) -> c_int;
    FPDF_LoadPage(Handle, c_int) -> Handle;
    FPDF_ClosePage(Handle);
    FPDF_RenderPageBitmap(Handle, Handle, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDF_GetFormType(Handle) -> c_int;
    FPDFDOC_InitFormFillEnvironment(Handle, *mut c_void) -> Handle;
    FPDFDOC_ExitFormFillEnvironment(Handle);
    FPDF_RemoveFormFieldHighlight(Handle);
    FORM_OnAfterLoadPage(Handle, Handle);
    FORM_OnBeforeClosePage(Handle, Handle);
    FPDF_FFLDraw(Handle, Handle, Handle, c_int, c_int, c_int, c_int, c_int, c_int);
    FPDFBitmap_CreateEx(c_int, c_int, c_int, *mut c_void, c_int) -> Handle;
    FPDFBitmap_FillRect(Handle, c_int, c_int, c_int, c_int, c_uint) -> c_int;
    FPDFBitmap_Destroy(Handle);
    FPDFText_LoadPage(Handle) -> Handle;
    FPDFText_ClosePage(Handle);
    FPDFText_CountChars(Handle) -> c_int;
    FPDFText_GetTextObject(Handle, c_int) -> Handle;
    FPDFText_GetUnicode(Handle, c_int) -> c_uint;
    FPDFText_GetLooseCharBox(Handle, c_int, *mut RectF) -> c_int;
    FPDFText_GetCharOrigin(Handle, c_int, *mut c_double, *mut c_double) -> c_int;
    FPDFText_GetFontSize(Handle, c_int) -> c_double;
    FPDFText_GetFontWeight(Handle, c_int) -> c_int;
    FPDFText_GetFontInfo(Handle, c_int, *mut c_void, c_ulong, *mut c_int) -> c_ulong;
    FPDFText_GetFillColor(Handle, c_int, *mut c_uint, *mut c_uint, *mut c_uint, *mut c_uint) -> c_int;
    FPDFText_GetMatrix(Handle, c_int, *mut MatrixF) -> c_int;
    FPDFLink_LoadWebLinks(Handle) -> Handle;
    FPDFLink_CountWebLinks(Handle) -> c_int;
    FPDFLink_GetURL(Handle, c_int, *mut c_ushort, c_int) -> c_int;
    FPDFLink_CountRects(Handle, c_int) -> c_int;
    FPDFLink_GetRect(Handle, c_int, c_int, *mut c_double, *mut c_double, *mut c_double, *mut c_double) -> c_int;
    FPDFLink_CloseWebLinks(Handle);
}

/// File name of the engine library on this OS.
pub const fn library_name() -> &'static str {
    if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    }
}
