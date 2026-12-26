//! Calls the real system services where that has no visible effect.

use feiye_platform::{ocr, shell, OcrImage};

#[test]
fn describes_the_system() {
    let s = shell();
    let i = s.info();
    assert_eq!(i.os, std::env::consts::OS);
    assert!(!i.version.is_empty() && !i.default_pdf_app);
    assert!(!s.font_dirs().is_empty());
    assert!(s.open_url("file:///etc/passwd").is_err() && s.open_url("\\\\server\\share").is_err());
    assert_eq!(s.reveal("no/such/file.pdf".as_ref()).err().unwrap().code(), "not_found");
    println!("{i:?} {:?}", s.font_dirs());
}

#[test]
fn text_recognition_works_or_explains_itself() {
    let gray = vec![255u8; 100 * 50];
    let image = OcrImage { width: 100, height: 50, gray: &gray, dpi: 300 };
    match ocr().languages() {
        Ok(l) if !l.is_empty() => assert!(ocr().recognize(&image, None).unwrap().words.is_empty(), "a blank page has no words"),
        Ok(_) => {}
        Err(e) => assert!(e.code() == "unsupported" && e.to_string().len() > 30, "{e}"),
    }
}
