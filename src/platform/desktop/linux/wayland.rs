//! Where the screens are in a Wayland session: their place in the desktop (from xdg-output), their
//! pixels and their scale. The pixels themselves come from the portal (`portal.rs`).

use super::super::desk::{place_scaled, Place};
use std::collections::HashMap;
use std::sync::OnceLock;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};

#[derive(Clone, Debug, Default)]
struct Output {
    /// From `wl_output`: for a compositor without xdg-output.
    at: (i32, i32),
    mode: (i32, i32),
    turned: bool,
    scale: i32,
    pos: Option<(i32, i32)>,
    size: Option<(i32, i32)>,
}

#[derive(Default)]
struct Found(HashMap<u32, Output>);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Found {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, u32> for Found {
    fn event(
        s: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let o = s.0.entry(*id).or_default();
        match event {
            wl_output::Event::Geometry { x, y, transform, .. } => {
                o.at = (x, y);
                use wl_output::Transform::*;
                o.turned = matches!(transform, WEnum::Value(_90 | _270 | Flipped90 | Flipped270));
            }
            wl_output::Event::Mode { flags: WEnum::Value(f), width, height, .. }
                if f.contains(wl_output::Mode::Current) =>
            {
                o.mode = (width, height);
            }
            wl_output::Event::Scale { factor } => o.scale = factor,
            _ => {}
        }
    }
}

impl Dispatch<zxdg_output_manager_v1::ZxdgOutputManagerV1, ()> for Found {
    fn event(
        _: &mut Self,
        _: &zxdg_output_manager_v1::ZxdgOutputManagerV1,
        _: zxdg_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, u32> for Found {
    fn event(
        s: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let o = s.0.entry(*id).or_default();
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => o.pos = Some((x, y)),
            zxdg_output_v1::Event::LogicalSize { width, height } => o.size = Some((width, height)),
            _ => {}
        }
    }
}

/// What the compositor offers that Blink needs to know about.
#[derive(Clone, Debug)]
struct Info {
    places: Vec<Place>,
    /// The clipboard can be set without a window.
    data_control: bool,
}

fn ask() -> Result<Info, String> {
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let (globals, mut queue) = registry_queue_init::<Found>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let manager: Option<zxdg_output_manager_v1::ZxdgOutputManagerV1> = globals.bind(&qh, 1..=3, ()).ok();
    let mut found = Found::default();
    let mut ids = Vec::new();
    let mut data_control = false;
    for g in globals.contents().clone_list() {
        data_control |= matches!(&*g.interface, "zwlr_data_control_manager_v1" | "ext_data_control_manager_v1");
        if g.interface == "wl_output" {
            let out: wl_output::WlOutput = globals.registry().bind(g.name, g.version.min(4), &qh, g.name);
            if let Some(m) = &manager {
                m.get_xdg_output(&out, &qh, g.name);
            }
            ids.push(g.name);
        }
    }
    // Twice: the xdg-output answers may come after the first round.
    for _ in 0..2 {
        queue.roundtrip(&mut found).map_err(|e| e.to_string())?;
    }
    let outputs: Vec<(u32, Output)> = ids.into_iter().filter_map(|id| Some((id, found.0.remove(&id)?))).collect();
    Ok(Info { places: arrange(&outputs), data_control })
}

fn arrange(outputs: &[(u32, Output)]) -> Vec<Place> {
    let list: Vec<_> = outputs
        .iter()
        .filter(|(_, o)| o.mode.0 > 0 && o.mode.1 > 0)
        .map(|(id, o)| {
            let (w, h) = if o.turned { (o.mode.1, o.mode.0) } else { o.mode };
            let scale = o.scale.max(1);
            let (x, y) = o.pos.unwrap_or(o.at);
            let (lw, lh) = o.size.filter(|s| s.0 > 0 && s.1 > 0).unwrap_or((w / scale, h / scale));
            let density = w as f32 / lw as f32;
            // Without fractional scaling in xdg-output both say the same.
            let ui = if density > 1.01 { density } else { scale as f32 };
            ([x as f64, y as f64, lw as f64, lh as f64], (w as u32, h as u32), ui, *id)
        })
        .collect();
    place_scaled(&list)
}

fn info() -> Result<&'static Info, String> {
    // Asked once: the processes that use it live shorter than a screen layout.
    static INFO: OnceLock<Result<Info, String>> = OnceLock::new();
    INFO.get_or_init(ask).as_ref().map_err(Clone::clone)
}

pub fn places() -> Result<Vec<Place>, String> {
    info().map(|i| i.places.clone())
}

pub fn has_data_control() -> bool {
    info().is_ok_and(|i| i.data_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_get_their_pixels_and_scale() {
        let laptop =
            Output { mode: (2880, 1800), scale: 2, pos: Some((0, 0)), size: Some((1920, 1200)), ..Output::default() };
        let turned = Output {
            mode: (1920, 1080),
            turned: true,
            scale: 1,
            pos: Some((1920, 0)),
            size: Some((1080, 1920)),
            ..Output::default()
        };
        let plain = Output { mode: (1280, 720), scale: 2, at: (3000, 0), ..Output::default() };
        let p = arrange(&[(7, laptop), (8, turned), (9, plain)]);
        assert_eq!((p[0].rect.w, p[0].rect.h, p[0].scale, p[0].id), (2880, 1800, 1.5, 7));
        assert_eq!((p[1].rect.w, p[1].rect.h), (1080, 1920));
        // Placed at the largest scale (2), so no screen covers another.
        assert_eq!((p[1].rect.x, p[1].scale), (3840, 1.0));
        assert_eq!((p[2].logical, p[2].scale), ([3000.0, 0.0, 640.0, 360.0], 2.0));
    }
}
