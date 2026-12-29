use platform_engine::{ocr, shell, OcrImage};

#[test]
fn describes_the_system() {
    let s = shell();
    let i = s.info();
    assert_eq!(i.os, std::env::consts::OS);
    assert!(!i.version.is_empty() && !i.default_pdf_app);
    assert!(!s.font_dirs().is_empty());
    assert!(s.open_url("file:///etc/passwd").is_err() && s.open_url("\\\\server\\share").is_err());
    assert_eq!(s.reveal("no/such/file.pdf".as_ref()).err().unwrap().code(), "not_found");
}

#[cfg(windows)]
#[test]
fn tells_its_own_files_from_those_of_others() {
    let file = std::env::temp_dir().join(format!("feiye-owner-{}", std::process::id()));
    std::fs::write(&file, b"").unwrap();
    // With administrator rights, new files belong to all administrators instead of the account.
    let me = format!("{}\\{}", std::env::var("USERDOMAIN").unwrap(), std::env::var("USERNAME").unwrap());
    let _ = std::process::Command::new("icacls").arg(&file).args(["/setowner", &me]).output();
    let mine = platform_engine::is_mine(&file);
    std::fs::remove_file(&file).unwrap();
    assert!(mine);
    let system = std::path::Path::new(&std::env::var_os("WINDIR").unwrap()).join("explorer.exe");
    assert!(!platform_engine::is_mine(&system) && !platform_engine::is_mine("no/such/file".as_ref()));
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
