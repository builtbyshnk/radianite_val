use gpui_kit::{point, px, size, App, Bounds, Pixels, Window};
use serde::{Deserialize, Serialize};

use crate::Desktop;

const FILE: &str = "native-window.json";

#[derive(Serialize, Deserialize)]
struct Geometry {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

pub fn restore(cx: &App) -> Option<Bounds<Pixels>> {
    let desktop = cx.global::<Desktop>();
    if !desktop.settings.remember_window_state {
        return None;
    }
    let bytes = std::fs::read(desktop.settings_path.with_file_name(FILE)).ok()?;
    let geometry: Geometry = serde_json::from_slice(&bytes).ok()?;
    let position = point(px(geometry.x), px(geometry.y));
    if !cx
        .displays()
        .into_iter()
        .any(|display| display.bounds().contains(&position))
    {
        return None;
    }
    Some(Bounds {
        origin: position,
        size: size(
            px(geometry.width.clamp(960., 1440.)),
            px(geometry.height.clamp(640., 1152.)),
        ),
    })
}

pub fn remember(window: &Window, cx: &App) {
    let desktop = cx.global::<Desktop>();
    if !desktop.settings.remember_window_state {
        return;
    }
    let bounds = window.window_bounds().get_bounds();
    let geometry = Geometry {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
    };
    if let Ok(bytes) = serde_json::to_vec(&geometry) {
        let path = desktop.settings_path.with_file_name(FILE);
        if let Err(error) = std::fs::write(path, bytes) {
            eprintln!("Could not save window geometry: {error}");
        }
    }
}
