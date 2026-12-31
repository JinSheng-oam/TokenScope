use std::collections::HashMap;

use slint::{ComponentHandle, Image};

use crate::{AppWindow, Theme};

fn original_icons() -> HashMap<&'static str, String> {
    let mut icons = HashMap::new();
    for entry in include_str!("../../desktop/src/lib/icons.ts").lines() {
        if let Some((name, svg)) = entry.trim().split_once(": `<svg") {
            if let Some((body, _)) = svg.split_once("</svg>") {
                icons.insert(name, format!("<svg{body}</svg>"));
            }
        }
    }
    let controls = include_str!("../../desktop/src/lib/WindowControls.svelte");
    for (name, fragment) in ["minimize", "restore", "maximize", "closeWindow"]
        .into_iter()
        .zip(controls.split("<svg").skip(1))
    {
        if let Some((body, _)) = fragment.split_once("</svg>") {
            icons.insert(name, format!("<svg{body}</svg>"));
        }
    }
    if let Some((_, fragment)) = include_str!("../../desktop/src/lib/DashboardTopbar.svelte")
        .split_once("<svg class=\"capsule-chevron\"")
    {
        if let Some((body, _)) = fragment.split_once("</svg>") {
            icons.insert(
                "chevronDown",
                format!("<svg{body}</svg>").replace("class:rotated={deviceMenuOpen}", ""),
            );
        }
    }
    icons
}

pub fn install(window: &AppWindow) {
    let images: HashMap<_, _> = original_icons()
        .into_iter()
        .filter_map(|(name, svg)| {
            let data = svg.replace("<svg ", "<svg xmlns=\"http://www.w3.org/2000/svg\" ");
            Image::load_from_svg_data(data.as_bytes())
                .ok()
                .map(|icon| (name, icon))
        })
        .collect();
    window
        .global::<Theme>()
        .on_icon(move |name| images.get(name.as_str()).cloned().unwrap_or_default());
}
