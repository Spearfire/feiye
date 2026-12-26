mod common;
use common::*;
use feiye_convert::{export_images, ImageColor, ImageExport, ImageFormat};
use feiye_core::Error;

fn options(format: ImageFormat, pattern: &str) -> ImageExport {
    ImageExport {
        format,
        pattern: pattern.into(),
        name: "report".into(),
        dpi: 72.0,
        color: ImageColor::Rgb,
        quality: 85,
        multipage: false,
        transparent: false,
        annotations: true,
    }
}

#[test]
fn every_format_and_colour_shows_the_same_page() {
    let (dir, v) = (Dir::new("formats"), view(&fixture("report.pdf")));
    use ImageFormat::*;
    let mean = |i: &image::DynamicImage| {
        let g = i.to_luma8();
        g.pixels().map(|p| p.0[0] as f64).sum::<f64>() / g.len() as f64
    };
    let mut expected = None;
    for format in [Png, Jpg, Tiff, Webp, Bmp] {
        for color in [ImageColor::Rgb, ImageColor::Gray, ImageColor::Mono] {
            // The image crate has no fax decoder; packed 1-bit BMP and TIFF are checked below.
            if color == ImageColor::Mono && matches!(format, Tiff) {
                continue;
            }
            let o = ImageExport { color, ..options(format, "{name}") };
            let files = export_images(&v, &dir, &[0], &o, &quiet).unwrap();
            let i = image::open(&files[0]).unwrap_or_else(|e| panic!("{format:?} {color:?}: {e}"));
            assert_eq!((i.width(), i.height()), (595, 842), "{format:?} {color:?}");
            let m = mean(&i);
            let e = *expected.get_or_insert(m);
            assert!((m - e).abs() < 4.0, "{format:?} {color:?}: {m} instead of {e}");
        }
    }
}

#[test]
fn multipage_tiff_has_every_page_and_its_resolution() {
    let (dir, v) = (Dir::new("multi"), view(&fixture("report.pdf")));
    for color in [ImageColor::Rgb, ImageColor::Mono] {
        let o = ImageExport { color, multipage: true, dpi: 100.0, ..options(ImageFormat::Tiff, "all") };
        let files = export_images(&v, &dir, &[0, 1, 2], &o, &quiet).unwrap();
        assert_eq!(files.len(), 1);
        let mut t = tiff::decoder::Decoder::new(std::fs::File::open(&files[0]).unwrap()).unwrap();
        let mut pages = 1;
        let dpi = t.get_tag_u32_vec(tiff::tags::Tag::XResolution).unwrap();
        assert_eq!(dpi[0] / dpi[1], 100);
        while t.more_images() {
            t.next_image().unwrap();
            pages += 1;
        }
        assert_eq!(pages, 3);
    }
}

#[test]
fn nothing_is_overwritten() {
    let (dir, v) = (Dir::new("names"), view(&fixture("report.pdf")));
    let o = options(ImageFormat::Png, "same");
    let mut files = export_images(&v, &dir, &[0, 1], &o, &quiet).unwrap();
    files.extend(export_images(&v, &dir, &[0, 1], &o, &quiet).unwrap());
    files.sort();
    files.dedup();
    assert_eq!(files.len(), 4);
    assert!(export_images(&v, &dir, &[0], &options(ImageFormat::Png, "{nope}"), &quiet).is_err());
    let outside = export_images(&v, &dir, &[0], &options(ImageFormat::Png, "../out"), &quiet).unwrap();
    assert_eq!(outside[0].parent(), Some(&*dir));
}

#[test]
fn cancelling_leaves_no_files() {
    let (dir, v) = (Dir::new("cancel"), view(&fixture("report.pdf")));
    let stop = |done: usize, _: usize| if done >= 2 { Err(Error::Cancelled) } else { Ok(()) };
    let r = export_images(&v, &dir, &[0, 1, 2, 3], &options(ImageFormat::Png, "{page}"), &stop);
    assert!(matches!(r, Err(Error::Cancelled)));
    assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 0);
}
