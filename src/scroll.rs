//! Scrolling ("full page") capture: scrolls the area under the selection with synthetic
//! mouse-wheel input, grabs a frame after each step and stitches the frames. It starts at
//! the current scroll position and goes down from there.
//!
//! This works with anything that scrolls on the mouse wheel (browsers, editors, chat apps,
//! Explorer). It cannot work for content that changes while scrolling (videos, animated
//! headers, lazy-loading placeholders); the stitcher stops cleanly when frames no longer
//! line up and returns what it has so far.
//!
//! The loop is the same on every system; grabbing, the wheel and the pointer come from a
//! [`Host`].

use crate::config::Config;
use crate::stitch::{nearly_equal, Step, Stitcher};
use image::RgbaImage;
use std::time::{Duration, Instant};

/// What the loop needs from the system, for one area of the screen.
pub trait Host {
    /// The area as it looks now.
    fn grab(&mut self) -> Option<RgbaImage>;
    /// Turns the mouse wheel over the area: negative scrolls down.
    fn wheel(&mut self, notches: i32);
    /// Puts the mouse pointer inside the area, where it causes the fewest hover effects.
    fn park_pointer(&mut self);
    /// Whether Esc is held down: stop and keep what there is.
    fn escape_pressed(&mut self) -> bool;
}

/// Grabs until two consecutive frames are the same (smooth scrolling / rendering done).
/// "The same" tolerates tiny changes such as a blinking text cursor, which would otherwise
/// keep every step waiting for the full timeout.
fn settled_frame(host: &mut dyn Host, delay: Duration) -> Option<RgbaImage> {
    let start = Instant::now();
    std::thread::sleep(delay);
    let mut prev = host.grab()?;
    loop {
        std::thread::sleep(Duration::from_millis(40));
        let cur = host.grab()?;
        if cur == prev || nearly_equal(&cur, &prev) || start.elapsed() > Duration::from_millis(1500) {
            return Some(cur);
        }
        prev = cur;
    }
}

/// Scrolls and captures an area of `w` x `h` pixels.
pub fn capture(host: &mut dyn Host, w: i32, h: i32, cfg: &Config) -> Option<RgbaImage> {
    if w < 40 || h < 40 {
        return host.grab();
    }
    let delay = Duration::from_millis(cfg.scroll_delay_ms.clamp(30, 2000) as u64);
    host.park_pointer();
    std::thread::sleep(Duration::from_millis(120));

    // Start from where the page is now: what is above the view stays out, so you choose
    // the starting point by scrolling there before capturing.
    let first = settled_frame(host, delay)?;
    if host.escape_pressed() {
        return Some(first);
    }

    let mut st = Stitcher::new(cfg.scroll_max_height);
    st.push(first, None);
    let mut notches = 2;
    let mut px_per_notch: Option<f32> = None;
    let mut retried = false;
    for _ in 0..1000 {
        if host.escape_pressed() {
            break;
        }
        host.wheel(-notches);
        let Some(frame) = settled_frame(host, delay) else { break };
        let hint = px_per_notch.map(|p| (p * notches as f32).round() as usize);
        match st.push(frame, hint) {
            Step::Appended(s) if s > 0 => {
                retried = false;
                let ppn = s as f32 / notches as f32;
                px_per_notch = Some(ppn);
                // Aim for ~45% of the view per step: fast, but with ample overlap.
                notches = ((h as f32 * 0.45) / ppn).floor().clamp(1.0, 25.0) as i32;
            }
            Step::Appended(_) => {}
            Step::Mismatch if !retried => {
                // Often content that was still loading or animating: give it time, then
                // compare again. If the step was too large, scroll back half of it.
                retried = true;
                std::thread::sleep(delay * 3);
                let Some(frame) = settled_frame(host, delay) else { break };
                match st.push(frame, hint) {
                    Step::Appended(_) => continue,
                    Step::Mismatch if notches > 1 => {
                        let back = notches / 2;
                        host.wheel(back);
                        notches -= back;
                        let Some(frame) = settled_frame(host, delay) else { break };
                        if !matches!(st.push(frame, None), Step::Appended(_)) {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            Step::NoChange | Step::Mismatch | Step::Full => break,
        }
    }
    st.finish()
}
