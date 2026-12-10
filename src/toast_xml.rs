//! The XML of a Windows toast notification, and the arguments its buttons send back.
//! Kept free of any Windows API so it can be tested anywhere.

pub struct Button<'a> {
    /// What the button shows: a word, or a symbol (with `tip` saying what it does).
    pub label: &'a str,
    /// Sent back to Blink when the button is pressed.
    pub action: u32,
    /// Shown on hover and read by screen readers, for a button that only shows a symbol.
    pub tip: Option<&'a str>,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str, action: u32) -> Self {
        Self { label, action, tip: None }
    }
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Control characters are not allowed in XML (a newline in the text is).
            c if (c as u32) < 0x20 && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

/// What a click sends back: which toast (`token`, so a click on an old toast can be ignored)
/// and which action.
pub fn arguments(token: u32, action: u32) -> String {
    format!("{token};{action}")
}

pub fn parse_arguments(s: &str) -> Option<(u32, u32)> {
    let (token, action) = s.split_once(';')?;
    Some((token.parse().ok()?, action.parse().ok()?))
}

/// The size of a screenshot's thumbnail in its toast: within 364 x 180 (where Windows shows an
/// inline image), keeping its shape, never larger than the screenshot.
pub fn thumb_size(w: u32, h: u32) -> (u32, u32) {
    let k = (364.0 / w.max(1) as f32).min(180.0 / h.max(1) as f32).min(1.0);
    (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1))
}

/// A toast with a title, a text, buttons, and optionally a picture under the text (`image`: a
/// local file). Clicking the toast itself does `click_action`.
pub fn toast(
    token: u32,
    title: &str,
    body: &str,
    click_action: u32,
    buttons: &[Button],
    image: Option<&std::path::Path>,
) -> String {
    let mut xml = format!(
        r#"<toast launch="{}" activationType="foreground"><visual><binding template="ToastGeneric"><text>{}</text>"#,
        escape(&arguments(token, click_action)),
        escape(title),
    );
    if !body.is_empty() {
        xml.push_str(&format!("<text>{}</text>", escape(body)));
    }
    if let Some(p) = image {
        xml.push_str(&format!(r#"<image src="{}"/>"#, escape(&file_uri(p))));
    }
    xml.push_str("</binding></visual>");
    if !buttons.is_empty() {
        xml.push_str("<actions>");
        for b in buttons {
            let tip = b.tip.map(|t| format!(r#" hint-toolTip="{}""#, escape(t))).unwrap_or_default();
            xml.push_str(&format!(
                r#"<action content="{}" arguments="{}" activationType="foreground"{tip}/>"#,
                escape(b.label),
                escape(&arguments(token, b.action)),
            ));
        }
        xml.push_str("</actions>");
    }
    xml.push_str("</toast>");
    xml
}

/// `file:///C:/path/to/file.png` for a local path (toasts take images as URIs).
fn file_uri(p: &std::path::Path) -> String {
    let s = p.display().to_string().replace('\\', "/");
    let s = s.trim_start_matches('/');
    let mut out = String::from("file:///");
    for c in s.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '#' => out.push_str("%23"),
            '%' => out.push_str("%25"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_roundtrip() {
        assert_eq!(parse_arguments(&arguments(7, 3)), Some((7, 3)));
        assert_eq!(parse_arguments("garbage"), None);
        assert_eq!(parse_arguments("1;x"), None);
    }

    #[test]
    fn toast_has_buttons_and_escapes_text() {
        let xml = toast(
            4,
            "Saved",
            r#"C:\Pictures\A & B <1>"#,
            1,
            &[
                Button::new("Open in editor", 1),
                Button::new("Save", 2),
                Button { label: "\u{1F4CC}", action: 3, tip: Some("Pin") },
            ],
            None,
        );
        assert!(xml.contains(r#"launch="4;1""#));
        assert!(xml.contains("C:\\Pictures\\A &amp; B &lt;1&gt;"));
        assert!(xml.contains(r#"<action content="Open in editor" arguments="4;1" activationType="foreground"/>"#));
        assert!(xml.contains(r#"<action content="Save" arguments="4;2" activationType="foreground"/>"#));
        assert!(xml.contains(
            "<action content=\"\u{1F4CC}\" arguments=\"4;3\" activationType=\"foreground\" hint-toolTip=\"Pin\"/>"
        ));
    }

    #[test]
    fn a_thumbnail_goes_under_the_text() {
        let xml = toast(1, "Hi", "", 1, &[], Some(std::path::Path::new(r"C:\Users\A B\t#1.png")));
        assert!(xml.contains(r#"<image src="file:///C:/Users/A%20B/t%231.png"/></binding>"#), "{xml}");
        assert_eq!(thumb_size(3840, 2160), (320, 180));
        assert_eq!(thumb_size(800, 200), (364, 91));
        assert_eq!(thumb_size(100, 50), (100, 50));
    }

    #[test]
    fn no_buttons_no_actions_element() {
        assert!(!toast(1, "Hi", "", 1, &[], None).contains("<actions>"));
    }
}
