//! «Скріншот → ШІ»: системні «Ножиці» (вибір області) → картинка в буфері → розпізнавання тексту
//! вбудованим OCR Windows → дії з текстом у хабі. Усе локально.

use crate::cliphist::Image;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

/// Відкрити вибір області екрана; результат прийде в `done` (текст або помилка).
pub fn start(done: fn(Result<String, String>)) {
    static DONE: std::sync::OnceLock<fn(Result<String, String>)> = std::sync::OnceLock::new();
    let _ = DONE.set(done);
    crate::cliphist::await_shot(|img| {
        if let Some(f) = DONE.get() {
            f(recognize(&img));
        }
    });
    crate::shell::open_settings("ms-screenclip:");
}

/// Розпізнати текст на картинці. Мови — з мовних налаштувань Windows (для яких встановлено OCR).
pub fn recognize(img: &Image) -> Result<String, String> {
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600) as usize;
    // занадто велику картинку зменшуємо вдвічі (поки не влізе)
    let (mut w, mut h, mut px) = (img.w, img.h, img.rgba.as_ref().clone());
    while w > max || h > max {
        let (nw, nh) = (w / 2, h / 2);
        let mut out = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                let s = ((y * 2) * w + x * 2) * 4;
                out[(y * nw + x) * 4..][..4].copy_from_slice(&px[s..s + 4]);
            }
        }
        (w, h, px) = (nw, nh, out);
    }
    // RGBA → BGRA
    for c in px.chunks_exact_mut(4) {
        c.swap(0, 2);
    }
    let run = || -> windows::core::Result<String> {
        let bmp = SoftwareBitmap::Create(BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
        let dw = DataWriter::new()?;
        dw.WriteBytes(&px)?;
        bmp.CopyFromBuffer(&dw.DetachBuffer()?)?;
        let read = |engine: &OcrEngine| -> windows::core::Result<String> {
            let res = engine.RecognizeAsync(&bmp)?.join()?;
            let mut lines = vec![];
            for l in res.Lines()? {
                lines.push(l.Text()?.to_string());
            }
            Ok(lines.join("\n"))
        };
        // Українського OCR у Windows немає: для кирилиці беремо найближчий кириличний (uk → ru → be → bg),
        // а якщо на картинці переважно латиниця — двигун мов профілю (зазвичай англійська).
        let mut cyr: Option<(usize, windows::Globalization::Language)> = None;
        for l in OcrEngine::AvailableRecognizerLanguages()? {
            let tag = l.LanguageTag()?.to_string().to_lowercase();
            if let Some(r) = ["uk", "ru", "be", "bg", "sr"].iter().position(|p| tag.starts_with(p)) {
                if cyr.as_ref().is_none_or(|(br, _)| r < *br) {
                    cyr = Some((r, l));
                }
            }
        }
        let latin = match OcrEngine::TryCreateFromUserProfileLanguages() {
            Ok(e) => read(&e)?,
            Err(_) => String::new(),
        };
        let Some((_, lang)) = cyr else { return Ok(latin) };
        let cyrillic = read(&OcrEngine::TryCreateFromLanguage(&lang)?)?;
        let share = |t: &str| {
            let letters = t.chars().filter(|c| c.is_alphabetic()).count().max(1);
            t.chars().filter(|c| ('\u{400}'..='\u{4FF}').contains(c)).count() as f32 / letters as f32
        };
        Ok(if share(&cyrillic) >= 0.2 { cyrillic } else { latin })
    };
    match run() {
        Ok(t) if !t.trim().is_empty() => Ok(t),
        Ok(_) => Err("На скріншоті не знайдено тексту".into()),
        Err(e) => Err(format!("Розпізнавання тексту недоступне: {}. Перевір, чи встановлено мовний пакет \
                               з розпізнаванням тексту (Параметри → Час і мова → Мова).", e.message())),
    }
}

#[cfg(test)]
mod tests {
    /// cargo test --release ocr_png -- --ignored  (HUB_OCR_PNG=шлях до png)
    #[test]
    #[ignore]
    fn ocr_png() {
        let path = std::env::var("HUB_OCR_PNG").expect("HUB_OCR_PNG");
        let img = crate::shell::decode_png(&std::fs::read(path).unwrap()).unwrap();
        let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
        let r = super::recognize(&crate::cliphist::Image { w: img.size[0], h: img.size[1], rgba: std::sync::Arc::new(rgba) });
        println!("OCR: {r:?}");
        assert!(r.is_ok());
    }
}
