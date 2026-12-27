use std::io::Cursor;

use arma_terrain_pack::{read_icons, GapReason, SharedPart};
use arma_terrain_testkit::oprw::Oprw;
use arma_terrain_testkit::rap::Rap::{self, Class, Set};
use arma_terrain_testkit::rap::Val::T;

use crate::common::{file, gap, Install};

/// A picture of 1 by 2 pixels: dark, then light and clear. Grey and alpha, packed as LZSS that
/// repeats nothing.
pub const PAA: [u8; 26] = [
    0x80, 0x80, 0, 0, 1, 0, 2, 0, 9, 0, 0, 0xff, 10, 255, 200, 0, 0xd1, 0xff, 0xff, 0xff, 0, 0, 0,
    0, 0, 0,
];

/// The same with both pixels dark, as the pictures of a dedicated server are of one colour.
const BLANK: [u8; 26] = [
    0x80, 0x80, 0, 0, 1, 0, 2, 0, 9, 0, 0, 0xff, 10, 255, 10, 255, 0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

fn icon(class: &'static str, picture: &'static str) -> Rap {
    Class(class, "", vec![Set("icon", T(picture))])
}

#[test]
fn icons_become_png() {
    let install = Install::new(&Oprw::default(), Vec::new());
    let classes = vec![
        icon("View-Tower", r"\ui\tower.paa"),
        icon("Rocks", r"ui\rock.paa"),
        icon("Lost", r"ui\lost.paa"),
        icon("Broken", r"ui\broken.paa"),
        icon("Blank", r"ui\blank.paa"),
        icon("Drawn", "#(argb,8,8,3)color(1,1,1,1)"),
        Class("Legend", "", vec![]),
    ];
    install.config(Vec::new(), vec![Class("RscMapControl", "", classes)]);
    let pictures: [(&str, &[u8]); 4] = [
        ("blank.paa", &BLANK),
        ("tower.paa", &PAA),
        ("rock.paa", &PAA),
        ("broken.paa", b"no"),
    ];
    install.put("game/ui.pbo", "ui", &pictures);
    let report = install.bake(&[SharedPart::Icons]);
    let icons = read_icons(&file(&report, SharedPart::Icons)).unwrap();
    let names: Vec<&str> = icons.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["rock", "viewtower"]);
    let mut png = png::Decoder::new(Cursor::new(&icons[1].png))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; png.output_buffer_size().unwrap()];
    let info = png.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (1, 2));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(pixels, [10, 10, 10, 255, 200, 200, 200, 0]);
    let gaps = [
        gap(r"ui\blank.paa", GapReason::Unreadable),
        gap(r"ui\broken.paa", GapReason::Unreadable),
        gap(r"ui\lost.paa", GapReason::Missing),
    ];
    assert_eq!(report.gaps, gaps);
}
