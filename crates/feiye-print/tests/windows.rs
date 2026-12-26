//! Real spooler round trip. Set FEIYE_TEST_PRINTER to a printer name and FEIYE_KEEP to a folder;
//! the job goes into `spool.prn` there instead of to the device.
#![cfg(windows)]

use feiye_platform::{Duplex, Ticket};
use feiye_print::*;
use feiye_render::Engine;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

#[test]
fn printers_can_always_be_listed() {
    let list = feiye_platform::printing().printers().unwrap();
    assert!(list.iter().filter(|p| p.default).count() <= 1);
    assert!(feiye_platform::printing().capabilities("No such printer", None).is_err());
}

#[test]
fn prints_through_the_driver() {
    let (Ok(name), Ok(keep)) = (std::env::var("FEIYE_TEST_PRINTER"), std::env::var("FEIYE_KEEP")) else { return };
    let backend = feiye_platform::printing();
    let printer = backend.printers().unwrap().into_iter().find(|p| p.name == name).expect("printer is listed");
    println!("{printer:?}");
    let caps = backend.capabilities(&name, None).unwrap();
    println!("{} papers {:?}\nbins {:?} duplex {} color {} dpis {:?} default {} {}", caps.papers.len(), &caps.papers[..caps.papers.len().min(3)], caps.bins, caps.duplex, caps.color, caps.dpis, caps.default_paper, caps.default_dpi);

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let engine = Engine::load(&root.join("vendor/pdfium/win-x64/bin/pdfium.dll")).unwrap();
    let bytes = Arc::new(std::fs::read(root.join("tests/fixtures/report.pdf")).unwrap());
    let doc = Document { view: Arc::new(engine.open(bytes.clone(), None).unwrap()), engine, bytes };
    let json = r#"{"pages":[0,1,2],"layout":{"type":"multiple","border":true},"duplex":"short"}"#;
    let settings: PrintSettings = serde_json::from_str(json).unwrap();
    let margins = |m: &feiye_platform::Media| {
        let r = backend.margins(&name, m, None);
        println!("margins {m:?} {r:?}");
        r
    };
    let pages = doc.view.page_sizes();
    let cx = Context { pages: &pages, papers: &caps.papers, default_paper: &caps.default_paper, margins: &margins, title: "t", date: "d" };
    let job = Job::new(doc, settings, &cx).unwrap();
    let mut ticket = Ticket {
        printer: name.clone(), job_name: "Feiye test".into(), copies: 2, collate: true, duplex: Duplex::Short, color: true, dpi: 150,
        bin: caps.bins.last().map(|b| b.id.clone()), tray_by_size: false, driver: None,
        output: Some(PathBuf::from(&keep).join("spool.prn")),
    };
    let seen = AtomicUsize::new(0);
    let progress = |done: usize, _: usize| {
        seen.store(done, Ordering::Relaxed);
        Ok(())
    };
    let run = Running { job: &job, progress: &progress };
    backend.print(&ticket, &run, &AtomicBool::new(false)).unwrap();
    println!("sent {} sides", seen.load(Ordering::Relaxed));
    assert!(seen.load(Ordering::Relaxed) >= 2);

    ticket.output = Some(PathBuf::from(&keep).join("cancelled.prn"));
    assert_eq!(backend.print(&ticket, &run, &AtomicBool::new(true)).err().unwrap().code(), "cancelled");
}
