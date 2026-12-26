//! Windows.Media.Ocr: offline, part of Windows 10 and later.

use super::*;
use ::windows::core::{Error as WinError, HSTRING};
use ::windows::Globalization::Language as WinLanguage;
use ::windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use ::windows::Media::Ocr::OcrEngine;
use ::windows::Storage::Streams::DataWriter;
use feiye_core::Error;

pub struct WindowsOcr;

fn failed(e: WinError) -> Error {
    Error::Unsupported(format!("Windows text recognition is not available: {}", e.message()))
}

fn describe(l: &WinLanguage) -> ::windows::core::Result<Language> {
    Ok(Language { id: l.LanguageTag()?.to_string_lossy(), name: l.DisplayName()?.to_string_lossy() })
}

impl Ocr for WindowsOcr {
    fn languages(&self) -> Result<Vec<Language>> {
        let read = || -> ::windows::core::Result<Vec<Language>> {
            let mut list = OcrEngine::AvailableRecognizerLanguages()?
                .into_iter()
                .map(|l| describe(&l))
                .collect::<::windows::core::Result<Vec<_>>>()?;
            // Fails when none of the user's languages has OCR; any installed one still works then.
            if let Ok(first) = OcrEngine::TryCreateFromUserProfileLanguages().and_then(|e| describe(&e.RecognizerLanguage()?)) {
                list.sort_by_key(|l| l.id != first.id);
            }
            Ok(list)
        };
        read().map_err(failed)
    }
    fn max_side(&self) -> u32 {
        OcrEngine::MaxImageDimension().unwrap_or(2600)
    }
    fn recognize(&self, img: &OcrImage, language: Option<&str>) -> Result<OcrPage> {
        let id = match language {
            Some(l) => l.to_string(),
            None => self.languages()?.into_iter().next().map(|l| l.id).unwrap_or_default(),
        };
        let engine = WinLanguage::CreateLanguage(&HSTRING::from(&id))
            .and_then(|l| OcrEngine::TryCreateFromLanguage(&l))
            .map_err(|_| Error::NotFound(format!("Windows has no text recognition for \"{id}\". Add the language in Windows Settings.")))?;
        let run = || -> ::windows::core::Result<OcrPage> {
            let w = DataWriter::new()?;
            w.WriteBytes(img.gray)?;
            let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
                &w.DetachBuffer()?,
                BitmapPixelFormat::Gray8,
                img.width as i32,
                img.height as i32,
            )?;
            let result = engine.RecognizeAsync(&bitmap)?.join()?;
            let mut page = OcrPage {
                words: vec![],
                // Null when the text is upright.
                angle: result.TextAngle().and_then(|a| a.Value()).unwrap_or(0.0),
            };
            for (line, l) in result.Lines()?.into_iter().enumerate() {
                for word in l.Words()? {
                    let r = word.BoundingRect()?;
                    page.words.push(OcrWord {
                        text: word.Text()?.to_string_lossy(),
                        rect: [r.X, r.Y, r.Width, r.Height].map(f64::from),
                        line,
                    });
                }
            }
            Ok(page)
        };
        run().map_err(failed)
    }
}
