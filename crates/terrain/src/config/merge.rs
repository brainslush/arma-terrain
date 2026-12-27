//! Merging the config files in the order the game loads the addons.

use std::collections::HashMap;
use std::path::PathBuf;

use super::rap::Tree;
use super::{GameConfig, Value};
use crate::{GameFiles, Skipped};

/// The path of the game's own config, which lies outside the addons.
const BASE: &str = r"bin\config.bin";

/// One `config.bin` with the addons it declares and those it needs loaded before it.
struct Addon {
    declares: Vec<String>,
    requires: Vec<String>,
    bytes: Vec<u8>,
    /// The place of its PBO in the sources.
    source: usize,
    /// The config every addon builds on. No addon says that it needs it.
    base: bool,
}

impl Addon {
    /// `None` when the file is damaged.
    fn parse(bytes: Vec<u8>, source: usize, base: bool) -> Option<Self> {
        let mut tree = Tree::default();
        tree.merge(&bytes, source)?;
        let mut addon = Self {
            declares: Vec::new(),
            requires: Vec::new(),
            bytes,
            source,
            base,
        };
        let patches = tree.node(Tree::ROOT).classes.get("cfgpatches");
        let mut names: Vec<_> = patches
            .iter()
            .flat_map(|&&id| &tree.node(id).classes)
            .collect();
        names.sort();
        for (name, &id) in names {
            addon.declares.push(name.clone());
            if let Some((Value::Array(list), _)) = tree.node(id).values.get("requiredaddons") {
                let names = list.iter().filter_map(Value::text);
                addon.requires.extend(names.map(str::to_lowercase));
            }
        }
        Some(addon)
    }
}

pub fn read(files: &GameFiles) -> GameConfig {
    let mut config = GameConfig {
        tree: Tree::default(),
        strings: HashMap::new(),
        sources: Vec::new(),
        skipped: Vec::new(),
    };
    let mut addons = Vec::new();
    files.visit(
        |name| {
            let file = name.rsplit(['\\', '/']).next();
            matches!(file, Some("config.bin" | "stringtable.xml"))
        },
        |pbo, name, content| {
            // Where the PBO is among the sources, or will be when the file can be read.
            let listed = config.sources.last().map(PathBuf::as_path) == Some(pbo);
            let source = config.sources.len() - usize::from(listed);
            let why = match content {
                Err(e) => Some(e.to_string()),
                Ok(bytes) if name.ends_with("xml") => {
                    let xml = String::from_utf8_lossy(&bytes);
                    let texts = texts(&xml).map(|(key, text)| (key, (text, source)));
                    config.strings.extend(texts);
                    None
                }
                Ok(bytes) => match Addon::parse(bytes, source, name == BASE) {
                    Some(addon) => {
                        addons.push(addon);
                        None
                    }
                    None => Some(format!("{name} is damaged")),
                },
            };
            if let Some(why) = why {
                config.skipped.push(Skipped {
                    file: pbo.to_owned(),
                    why,
                });
            } else if !listed {
                config.sources.push(pbo.to_owned());
            }
        },
    );
    addons.sort_by_key(|a| !a.base);
    for at in load_order(&addons) {
        // It was read whole once, so it merges whole.
        let _ = config.tree.merge(&addons[at].bytes, addons[at].source);
    }
    config.tree.join_lists();
    config
}

/// The addons, each after those it requires, else in the order given.
fn load_order(addons: &[Addon]) -> Vec<usize> {
    let by_name: HashMap<&str, usize> = addons
        .iter()
        .enumerate()
        .flat_map(|(at, a)| a.declares.iter().map(move |name| (name.as_str(), at)))
        .collect();
    let mut seen = vec![false; addons.len()];
    let mut order = Vec::with_capacity(addons.len());
    for first in 0..addons.len() {
        if std::mem::replace(&mut seen[first], true) {
            continue;
        }
        // Depth first, by hand: the chain of requirements may be long.
        let mut open = vec![(first, addons[first].requires.iter())];
        while let Some((at, requires)) = open.last_mut() {
            if let Some(name) = requires.next() {
                if let Some(&next) = by_name.get(name.as_str()) {
                    if !std::mem::replace(&mut seen[next], true) {
                        open.push((next, addons[next].requires.iter()));
                    }
                }
            } else {
                order.push(*at);
                open.pop();
            }
        }
    }
    order
}

/// The keys of a `stringtable.xml` in lower case, with their English, else original text.
fn texts(xml: &str) -> impl Iterator<Item = (String, String)> + '_ {
    xml.split("<Key ID=\"").skip(1).filter_map(|key| {
        let (id, rest) = key.split_once('"')?;
        let body = rest.split("</Key>").next()?;
        let text = element(body, "English").or_else(|| element(body, "Original"))?;
        Some((id.to_lowercase(), unescaped(text)))
    })
}

fn element<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = xml.split_once(&format!("<{tag}>"))?;
    Some(rest.split_once(&format!("</{tag}>"))?.0)
}

fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
