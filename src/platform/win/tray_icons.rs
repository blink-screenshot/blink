//! Icons for the tray menu: simple line icons on a 24 x 24 grid (the style of Fluent /
//! Lucide icons), rasterized at the menu's DPI and handed to Windows as 32-bit ARGB bitmaps.
//! The capture modes that are on the overlay's mode bar use the bar's own icons (see
//! `capture_bar::mode_icon`), so a mode looks the same in both places.

pub use crate::line_icons::Icon;
use eframe::egui::Color32;
use tiny_skia::{Paint, PathBuilder, Pixmap, Stroke, Transform};
use windows_sys::Win32::Graphics::Gdi::{
    CreateDIBSection, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};

/// Renders an icon at `size` pixels into a premultiplied 32-bit bottom-up DIB for menus.
pub fn bitmap(icon: Icon, size: u32, color: Color32) -> HBITMAP {
    match crate::line_icons::render(icon, size, color) {
        Some(pm) => dib(&pm),
        None => std::ptr::null_mut(),
    }
}

/// A screenshot preview for the History menu: fitted in a box of `w` x `h` pixels, centered,
/// with a thin outline in `color` so light screenshots stand out on a light menu.
pub fn thumbnail(img: &image::RgbaImage, w: u32, h: u32, color: Color32) -> HBITMAP {
    let (w, h) = (w.max(8), h.max(8));
    let Some(mut pm) = Pixmap::new(w, h) else { return std::ptr::null_mut() };
    let s = ((w - 2) as f32 / img.width() as f32).min((h - 2) as f32 / img.height() as f32);
    let tw = ((img.width() as f32 * s).round() as u32).clamp(1, w - 2);
    let th = ((img.height() as f32 * s).round() as u32).clamp(1, h - 2);
    let small = image::imageops::resize(img, tw, th, image::imageops::FilterType::Triangle);
    let (ox, oy) = ((w - tw) / 2, (h - th) / 2);
    let data = pm.data_mut();
    for (x, y, p) in small.enumerate_pixels() {
        let i = (((oy + y) * w + ox + x) * 4) as usize;
        let a = p[3] as u32;
        let pre = |c: u8| (c as u32 * a / 255) as u8;
        data[i..i + 4].copy_from_slice(&[pre(p[0]), pre(p[1]), pre(p[2]), p[3]]);
    }
    let mut pb = PathBuilder::new();
    pb.push_rect(
        tiny_skia::Rect::from_xywh(ox as f32 - 0.5, oy as f32 - 0.5, tw as f32 + 1.0, th as f32 + 1.0).unwrap(),
    );
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        let [r, g, b, _] = color.to_srgba_unmultiplied();
        paint.set_color_rgba8(r, g, b, 90);
        pm.stroke_path(&path, &paint, &Stroke { width: 1.0, ..Default::default() }, Transform::identity(), None);
    }
    dib(&pm)
}

/// The tray icon while recording: a red dot with a thin dark rim, so it stands out on a light
/// and on a dark taskbar.
pub fn recording_icon(size: u32) -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, ICONINFO};
    let size = size.max(16);
    let Some(mut pm) = Pixmap::new(size, size) else { return std::ptr::null_mut() };
    let c = size as f32 / 2.0;
    let mut pb = PathBuilder::new();
    pb.push_circle(c, c, size as f32 * 0.36);
    if let Some(dot) = pb.finish() {
        let mut paint = Paint::default();
        let r = crate::theme::RECORD;
        paint.set_color_rgba8(r.r(), r.g(), r.b(), 255);
        paint.anti_alias = true;
        pm.fill_path(&dot, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
        paint.set_color_rgba8(0, 0, 0, 90);
        let stroke = Stroke { width: (size as f32 / 16.0).max(1.0), ..Default::default() };
        pm.stroke_path(&dot, &paint, &stroke, Transform::identity(), None);
    }
    unsafe {
        let color = dib(&pm);
        // Every pixel's transparency comes from the color bitmap; the mask only has to exist.
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, std::ptr::null());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

/// A premultiplied 32-bit bottom-up DIB (what menus expect) of a pixmap.
fn dib(pm: &Pixmap) -> HBITMAP {
    let (w, h) = (pm.width(), pm.height());
    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: h as i32, // bottom-up: what menus expect
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let screen = GetDC(std::ptr::null_mut());
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        ReleaseDC(std::ptr::null_mut(), screen);
        if bmp.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        let row = w as usize * 4;
        for (y, src) in pm.data().chunks_exact(row).enumerate() {
            let d = &mut dst[(h as usize - 1 - y) * row..][..row];
            for (o, p) in d.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                o.copy_from_slice(&[p[2], p[1], p[0], p[3]]); // RGBA -> BGRA (premultiplied)
            }
        }
        bmp
    }
}
