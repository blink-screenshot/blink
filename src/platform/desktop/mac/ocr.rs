//! Text recognition with Vision, which is part of macOS and works offline.

use super::cg;
use crate::i18n::Language;
use crate::ocr::{Bounds, Engine, Line, OcrError, Page, Word};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2::{msg_send, AnyThread};
use objc2_core_foundation::{CFRetained, CGRect};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSLocale, NSRange, NSString};
use objc2_vision::{
    VNImageOption, VNImageRequestHandler, VNRecognizeTextRequest, VNRecognizedText, VNRectangleObservation, VNRequest,
    VNRequestTextRecognitionLevel,
};
use std::ffi::c_void;

struct Vision;

pub fn ocr_engine() -> Result<Box<dyn Engine>, OcrError> {
    Ok(Box::new(Vision))
}

/// The languages to read with: those of the user first, and English.
fn languages(request: &VNRecognizeTextRequest) -> Vec<Retained<NSString>> {
    // SAFETY: only asks for a list.
    let Ok(all) = (unsafe { request.supportedRecognitionLanguagesAndReturnError() }) else { return Vec::new() };
    let all: Vec<String> = all.iter().map(|l| l.to_string()).collect();
    let ui = match crate::i18n::language() {
        Language::English => "en",
        Language::Dutch => "nl",
        Language::German => "de",
        Language::French => "fr",
        Language::Spanish => "es",
        Language::Portuguese => "pt",
        Language::Turkish => "tr",
    };
    let mut want: Vec<String> = NSLocale::preferredLanguages().iter().map(|l| l.to_string()).take(3).collect();
    want.extend([ui.to_string(), "en".to_string()]);
    choose(&want, &all).iter().map(|l| NSString::from_str(l)).collect()
}

/// The ones of `have` (`en-US`, `nl-NL`, `zh-Hans`) that go with `want` (`nl-NL`, `en-NL`, `de`).
fn choose(want: &[String], have: &[String]) -> Vec<String> {
    let base = |l: &str| l.split('-').next().unwrap_or_default().to_lowercase();
    let mut out: Vec<String> = Vec::new();
    for w in want {
        let found = have.iter().find(|h| *h == w).or_else(|| have.iter().find(|h| base(h) == base(w)));
        if let Some(h) = found.filter(|h| !out.contains(h)) {
            out.push(h.clone());
        }
    }
    out
}

/// A picture for the system from BGRA pixels.
fn to_cg(bgra: &[u8], w: u32, h: u32) -> Option<CFRetained<cg::CGImage>> {
    let mut px = bgra.get(..w as usize * h as usize * 4)?.to_vec();
    // SAFETY: a name that is part of the system.
    let space = cg::CGColorSpace::with_name(Some(unsafe { cg::kCGColorSpaceSRGB }))?;
    let info = cg::CGImageAlphaInfo::NoneSkipFirst.0 | cg::CGImageByteOrderInfo::Order32Little.0;
    // SAFETY: `px` is as large as these sizes say and outlives the context; the picture is a copy.
    unsafe {
        let data = px.as_mut_ptr() as *mut c_void;
        let ctx = cg::CGBitmapContextCreate(data, w as usize, h as usize, 8, w as usize * 4, Some(&space), info)?;
        cg::CGBitmapContextCreateImage(Some(&ctx))
    }
}

impl Engine for Vision {
    fn max_dimension(&self) -> u32 {
        8000
    }

    fn read(&self, bgra: &[u8], w: u32, h: u32) -> Result<Page, OcrError> {
        autoreleasepool(|_| {
            let image = to_cg(bgra, w, h).ok_or_else(|| OcrError::Failed("no picture".into()))?;
            let request = VNRecognizeTextRequest::new();
            request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
            request.setUsesLanguageCorrection(true);
            let langs = languages(&request);
            if !langs.is_empty() {
                request.setRecognitionLanguages(&NSArray::from_retained_slice(&langs));
            }
            let none = NSDictionary::<VNImageOption, AnyObject>::new();
            // SAFETY: an empty dictionary has no values of the wrong type.
            let handler = unsafe {
                VNImageRequestHandler::initWithCGImage_options(VNImageRequestHandler::alloc(), &image, &none)
            };
            let job: &VNRequest = &request;
            handler
                .performRequests_error(&NSArray::from_slice(&[job]))
                .map_err(|e| OcrError::Failed(e.localizedDescription().to_string()))?;
            let mut page = Page::default();
            for seen in request.results().iter().flat_map(|r| r.iter()) {
                let Some(text) = seen.topCandidates(1).firstObject() else { continue };
                // SAFETY: a property of every observation; only used where a word has no place.
                let whole = unsafe { seen.boundingBox() };
                let words = words(&text, |r| r.unwrap_or(whole), w as f64, h as f64);
                if !words.is_empty() {
                    page.lines.push(Line { words });
                }
            }
            // From the top down: Vision goes by how sure it is.
            page.lines.sort_by(|a, b| {
                let (a, b) = (a.rect(), b.rect());
                a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
            });
            Ok(page)
        })
    }
}

/// The words of a line, each with its place. Vision measures from the bottom left, from 0 to 1.
fn words(text: &VNRecognizedText, or_line: impl Fn(Option<CGRect>) -> CGRect, w: f64, h: f64) -> Vec<Word> {
    let string = text.string().to_string();
    split(&string)
        .into_iter()
        .map(|(word, start, len)| {
            let range = NSRange::new(start, len);
            // SAFETY: the range is inside the text.
            let found: Result<Retained<VNRectangleObservation>, Retained<NSError>> =
                unsafe { msg_send![text, boundingBoxForRange: range, error: _] };
            // SAFETY: a property of every observation.
            let b = or_line(found.ok().map(|o| unsafe { o.boundingBox() }));
            let rect = Bounds::new(
                (b.origin.x * w) as f32,
                ((1.0 - b.origin.y - b.size.height) * h) as f32,
                (b.size.width * w) as f32,
                (b.size.height * h) as f32,
            );
            Word { text: word, rect }
        })
        .collect()
}

/// The words with where they start and how long they are, in the units of an NSString (UTF-16).
fn split(s: &str) -> Vec<(String, usize, usize)> {
    let mut out: Vec<(String, usize, usize)> = Vec::new();
    let mut at = 0;
    let mut open = false;
    for c in s.chars() {
        let n = c.len_utf16();
        if c.is_whitespace() {
            open = false;
        } else if open {
            if let Some(w) = out.last_mut() {
                w.0.push(c);
                w.2 += n;
            }
        } else {
            out.push((c.to_string(), at, n));
            open = true;
        }
        at += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_counted_like_nsstring_does() {
        let w = split("Hi 🙂 you");
        assert_eq!(w, [("Hi".into(), 0, 2), ("🙂".into(), 3, 2), ("you".into(), 6, 3)]);
    }

    #[test]
    fn reads_with_the_users_languages_and_english() {
        let s = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let have = s(&["en-US", "fr-FR", "de-DE", "nl-NL"]);
        assert_eq!(choose(&s(&["nl-NL", "en-NL", "nl", "en"]), &have), s(&["nl-NL", "en-US"]));
        assert_eq!(choose(&s(&["xx"]), &have), Vec::<String>::new());
    }

    #[test]
    fn vision_reads_a_line_where_it_is() {
        // Black text on white, drawn by Blink itself.
        let (w, h) = (900, 200);
        let mut pm = tiny_skia::Pixmap::new(w, h).expect("a picture");
        pm.fill(tiny_skia::Color::WHITE);
        let fonts = crate::render::Fonts::load();
        let at = eframe::egui::pos2(60.0, 70.0);
        crate::render::draw_text_px(
            &mut pm,
            fonts.font(false, false),
            "Hello Blink 2024",
            48.0,
            at,
            eframe::egui::Color32::BLACK,
        );
        let bgra: Vec<u8> = pm.data().chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        let page = ocr_engine().and_then(|e| e.read(&bgra, w, h)).expect("read");
        assert_eq!(page.all_text(), "Hello Blink 2024");
        let r = page.lines[0].words[0].rect;
        assert!((r.x - 60.0).abs() < 20.0 && r.y > 40.0 && r.bottom() < 150.0, "{r:?}");
    }
}
