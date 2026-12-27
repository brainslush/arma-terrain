//! The kinds of road a world's `roadslib.cfg` defines.

use std::collections::HashMap;

use super::RoadClass;

/// Class and width by number, from a lower-case text of classes such as
/// `class road0001 { width = 14; map = "main road"; };`.
pub fn types(text: &str) -> HashMap<u32, (RoadClass, Option<f32>)> {
    let mut types = HashMap::new();
    let mut current = None;
    let code = text.lines().map(|l| l.split("//").next().unwrap_or(l));
    for statement in code.flat_map(|l| l.split(['{', '}', ';'])).map(str::trim) {
        if let Some(name) = statement.strip_prefix("class ") {
            current = name
                .trim()
                .strip_prefix("road")
                .and_then(|n| n.parse().ok());
        } else if let (Some(id), Some((key, value))) = (current, statement.split_once('=')) {
            let kind = types.entry(id).or_insert((RoadClass::Main, None));
            let value = value.trim().trim_matches('"');
            match key.trim() {
                "map" => kind.0 = class(value),
                "width" => {
                    kind.1 = value
                        .parse()
                        .ok()
                        .filter(|w: &f32| w.is_normal() && *w > 0.0);
                }
                _ => {}
            }
        }
    }
    types
}

fn class(map: &str) -> RoadClass {
    match map {
        "track" => RoadClass::Track,
        "trail" | "path" => RoadClass::Path,
        _ => RoadClass::Main,
    }
}
