//! Windows' built-in OCR (Windows.Media.Ocr, the engine behind Snipping Tool's text actions).
//! No install needed; uses the English OCR language that ships with English Windows
//! (other systems: Settings > Time & language > Language > add English).
//!
//! Verified on PC 2026-11-28 (crys names read correctly).

use crys_kernel::platform::OcrRequest;
use crys_kernel::vision::Frame;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

pub struct WinOcr {
    engine: OcrEngine,
    max_dim: u32,
}

impl WinOcr {
    pub fn new() -> Result<Self, String> {
        // WinRT needs the thread initialised; "already initialised" is fine.
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
        }
        let e = |e: windows::core::Error| format!("Windows OCR: {e}");
        let en = Language::CreateLanguage(&HSTRING::from("en-US")).map_err(e)?;
        let engine = if OcrEngine::IsLanguageSupported(&en).map_err(e)? {
            OcrEngine::TryCreateFromLanguage(&en).map_err(e)?
        } else {
            OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| {
                "Windows OCR has no English language installed (Settings > Time & language > Language > Add English)".to_string()
            })?
        };
        let max_dim = OcrEngine::MaxImageDimension().map_err(e)?;
        Ok(WinOcr { engine, max_dim })
    }

    pub fn ocr(&self, img: &Frame, _req: &OcrRequest) -> Result<String, String> {
        Ok(self.lines(img)?.into_iter().map(|(t, _)| t).collect::<Vec<_>>().join("\n"))
    }

    /// Every line with its box (union of its words' boxes), in `img` pixels.
    pub fn lines(&self, img: &Frame) -> Result<Vec<(String, [f32; 4])>, String> {
        let e = |e: windows::core::Error| format!("Windows OCR: {e}");
        // Too-large images are rejected; the kernel's crops are far below the limit,
        // but guard anyway by downscaling.
        let mut k = 1.0f32;
        let img = if img.width.max(img.height) > self.max_dim {
            k = self.max_dim as f32 / img.width.max(img.height) as f32;
            let rgba = image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone()).ok_or("bad frame")?;
            let r = image::imageops::resize(&rgba, (img.width as f32 * k) as u32, (img.height as f32 * k) as u32, image::imageops::FilterType::Triangle);
            Frame::new(r.width(), r.height(), r.into_raw())
        } else {
            img.clone()
        };
        // RGBA -> BGRA
        let mut bgra = img.rgba.clone();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let writer = DataWriter::new().map_err(e)?;
        writer.WriteBytes(&bgra).map_err(e)?;
        let buffer = writer.DetachBuffer().map_err(e)?;
        let bmp = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, img.width as i32, img.height as i32).map_err(e)?;
        let result = self.engine.RecognizeAsync(&bmp).map_err(e)?.get().map_err(e)?;
        let mut lines = vec![];
        for line in result.Lines().map_err(e)? {
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for w in line.Words().map_err(e)? {
                let r = w.BoundingRect().map_err(e)?;
                x0 = x0.min(r.X);
                y0 = y0.min(r.Y);
                x1 = x1.max(r.X + r.Width);
                y1 = y1.max(r.Y + r.Height);
            }
            if x0 > x1 {
                continue;
            }
            lines.push((line.Text().map_err(e)?.to_string(), [x0 / k, y0 / k, x1 / k, y1 / k]));
        }
        Ok(lines)
    }
}
