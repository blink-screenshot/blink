//! Text recognition with Tesseract, when it is installed (`tesseract-ocr`). It works offline and
//! reads the languages that are installed with it.

use crate::i18n::Language;
use crate::ocr::{Bounds, Engine, Line, OcrError, Page, Word};
use std::io::Write;
use std::process::{Command, Stdio};

struct Tesseract {
    languages: String,
}

pub fn ocr_engine() -> Result<Box<dyn Engine>, OcrError> {
    let out = Command::new("tesseract").arg("--list-langs").stdin(Stdio::null()).output();
    let Ok(out) = out else { return Err(OcrError::Unsupported) };
    // Older versions list them on stderr.
    let said = [out.stdout, out.stderr].concat();
    let languages = choose(&String::from_utf8_lossy(&said), crate::i18n::language(), &locale());
    if languages.is_empty() {
        return Err(OcrError::NoLanguage);
    }
    Ok(Box::new(Tesseract { languages }))
}

fn locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

/// The languages to read with: the user's own first, and English. Each one makes it slower, so not
/// every language that happens to be installed.
fn choose(list: &str, ui: Language, locale: &str) -> String {
    let have: Vec<&str> = list
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains(' ') && !matches!(*l, "osd" | "equ" | "snum"))
        .collect();
    let of_locale = match locale.split(['_', '.', '@']).next().unwrap_or_default() {
        "nl" => "nld",
        "de" => "deu",
        "fr" => "fra",
        "es" => "spa",
        "pt" => "por",
        "tr" => "tur",
        "it" => "ita",
        "pl" => "pol",
        "sv" => "swe",
        "da" => "dan",
        "nb" | "nn" | "no" => "nor",
        "fi" => "fin",
        "cs" => "ces",
        "ru" => "rus",
        "uk" => "ukr",
        "ja" => "jpn",
        "ko" => "kor",
        "zh" => "chi_sim",
        _ => "eng",
    };
    let of_ui = match ui {
        Language::English => "eng",
        Language::Dutch => "nld",
        Language::German => "deu",
        Language::French => "fra",
        Language::Spanish => "spa",
        Language::Portuguese => "por",
        Language::Turkish => "tur",
    };
    let mut out: Vec<&str> = Vec::new();
    for l in [of_locale, of_ui, "eng"] {
        if have.contains(&l) && !out.contains(&l) {
            out.push(l);
        }
    }
    if out.is_empty() {
        out.extend(have.first());
    }
    out.join("+")
}

impl Engine for Tesseract {
    fn max_dimension(&self) -> u32 {
        4000
    }

    fn read(&self, bgra: &[u8], w: u32, h: u32) -> Result<Page, OcrError> {
        let failed = |e: String| OcrError::Failed(e);
        let mut child = Command::new("tesseract")
            // Scattered text: a screen is not a page with one column.
            .args(["stdin", "stdout", "-l", &self.languages, "--psm", "11", "--dpi", "150", "tsv"])
            // One thread each is faster than several that get in each other's way.
            .env("OMP_THREAD_LIMIT", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| failed(e.to_string()))?;
        // A plain grey picture (PGM): quick to write and to read.
        let mut pgm = format!("P5\n{w} {h}\n255\n").into_bytes();
        pgm.extend(
            bgra[..(w * h * 4) as usize]
                .chunks_exact(4)
                .map(|p| ((p[0] as u32 * 29 + p[1] as u32 * 150 + p[2] as u32 * 77) >> 8) as u8),
        );
        let mut stdin = child.stdin.take().ok_or_else(|| failed("stdin".into()))?;
        let writer = std::thread::spawn(move || stdin.write_all(&pgm));
        let out = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
        writer.join().ok();
        if !out.status.success() {
            return Err(failed(String::from_utf8_lossy(&out.stderr).trim().to_string()));
        }
        Ok(parse(&String::from_utf8_lossy(&out.stdout)))
    }
}

/// Tesseract's table: level, page, block, paragraph, line, word, left, top, width, height,
/// confidence, text. Words are level 5.
fn parse(tsv: &str) -> Page {
    let mut page = Page::default();
    let mut current = None;
    for row in tsv.lines() {
        let c: Vec<&str> = row.splitn(12, '\t').collect();
        let [level, _, block, par, line, _, x, y, w, h, conf, text] = c[..] else { continue };
        let num = |s: &str| s.parse::<f32>().unwrap_or(0.0);
        // Below this it is an icon or a line that looked like a letter.
        if level != "5" || text.trim().is_empty() || num(conf) < 30.0 {
            continue;
        }
        let key = (block.to_string(), par.to_string(), line.to_string());
        if current.as_ref() != Some(&key) {
            current = Some(key);
            page.lines.push(Line::default());
        }
        let word = Word { text: text.trim().to_string(), rect: Bounds::new(num(x), num(y), num(w), num(h)) };
        if let Some(l) = page.lines.last_mut() {
            l.words.push(word);
        }
    }
    join_lines(page)
}

/// Scattered-text mode cuts a line at every wide gap: parts on the same height that are close
/// enough to be one sentence go together again.
fn join_lines(mut page: Page) -> Page {
    page.lines.sort_by(|a, b| {
        let (a, b) = (a.rect(), b.rect());
        a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
    });
    let mut out: Vec<Line> = Vec::new();
    for line in page.lines.drain(..) {
        let r = line.rect();
        let same = out.iter_mut().rev().take(12).find(|o| {
            let p = o.rect();
            let over = p.bottom().min(r.bottom()) - p.y.max(r.y);
            let high = p.h.min(r.h);
            let gap = (r.x - p.right()).max(p.x - r.right());
            over > high * 0.6 && p.h.max(r.h) < high * 1.8 && gap > -high && gap < high * 1.2
        });
        match same {
            Some(o) => {
                o.words.extend(line.words);
                o.words.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
            }
            None => out.push(line),
        }
    }
    page.lines = out;
    page
}

/// The page of Tesseract about installing languages.
pub fn open_language_settings() {
    super::open("https://tesseract-ocr.github.io/tessdoc/Installation.html".as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_with_the_users_languages_and_english() {
        let list = "List of available languages in \"/usr/share/tessdata/\" (4):\neng\nnld\nosd\ndeu\n";
        assert_eq!(choose(list, Language::English, "nl_NL.UTF-8"), "nld+eng");
        assert_eq!(choose(list, Language::German, "en_US.UTF-8"), "eng+deu");
        assert_eq!(choose("fra\n", Language::English, "C"), "fra");
        assert_eq!(choose("osd\n", Language::English, "C"), "");
    }

    #[test]
    fn the_table_becomes_lines_of_words() {
        let head = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n";
        let tsv = format!(
            "{head}4\t1\t1\t1\t1\t0\t10\t10\t90\t12\t-1\t\n\
             5\t1\t1\t1\t1\t1\t10\t10\t40\t12\t96.5\tHello\n\
             5\t1\t1\t1\t1\t2\t55\t10\t45\t12\t95\tworld\n\
             5\t1\t2\t1\t1\t1\t108\t10\t30\t12\t90\tagain\n\
             5\t1\t3\t1\t1\t1\t10\t40\t30\t12\t90\tnext\n\
             5\t1\t4\t1\t1\t1\t300\t40\t30\t12\t90\tcolumn\n\
             5\t1\t5\t1\t1\t1\t10\t70\t30\t12\t3\t~|\n"
        );
        let p = parse(&tsv);
        assert_eq!(p.all_text(), "Hello world again\nnext\ncolumn");
        assert_eq!(p.lines[0].words[1].rect, Bounds::new(55.0, 10.0, 45.0, 12.0));
    }
}
