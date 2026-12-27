//! The part `icons`: the pictures of the game's map icons as PNG.

use arma_terrain::{Picture, TerrainError};
use arma_terrain_pack::{write_icons, Icon};

use super::Built;
use crate::facts::Facts;
use crate::BakeError;

/// The name of an icon, from its class or from what a model says to be on the map.
pub fn name(text: &str) -> String {
    let letters = text.chars().filter(|c| !matches!(c, ' ' | '-' | '_'));
    match letters.collect::<String>().to_lowercase() {
        name if name == "rocks" => "rock".to_owned(),
        name => name,
    }
}

pub fn icons(facts: &Facts<'_>) -> Result<Built<'static>, BakeError> {
    let mut icons = Vec::new();
    let mut unreadable = Vec::new();
    for (name, icon) in &facts.icons {
        let png = match Picture::read(facts.files, &icon.texture) {
            Err(TerrainError::Missing(_)) => continue,
            Err(TerrainError::Unreadable { why, .. }) => Err(why),
            picture => drawn(&picture?),
        };
        match png {
            Ok(png) => icons.push(Icon {
                name: name.clone(),
                png,
            }),
            Err(why) => unreadable.push((icon.texture.to_string(), why)),
        }
    }
    Ok(Built {
        unreadable,
        ..Built::new(move |file| write_icons(&icons, file))
    })
}

/// The picture as PNG. One of a single colour shows nothing; those of a dedicated server are.
fn drawn(picture: &Picture) -> Result<Vec<u8>, String> {
    let (pixels, _) = picture.rgba().as_chunks::<4>();
    if pixels.iter().all(|p| Some(p) == pixels.first()) {
        return Err("it is blank".to_owned());
    }
    png(picture).map_err(|e| e.to_string())
}

fn png(picture: &Picture) -> Result<Vec<u8>, png::EncodingError> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, picture.width(), picture.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(picture.rgba())?;
    writer.finish()?;
    Ok(bytes)
}
