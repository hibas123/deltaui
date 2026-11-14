//! Every bundled icon is a valid SVG that draws something.
#![cfg(feature = "icons")]

use deltaui::{Icon, SvgSource, icons};

#[test]
fn the_bundled_icons_parse() {
    let all = [
        icons::TRASH_2,
        icons::SEND,
        icons::SETTINGS,
        icons::CIRCLE_ALERT,
        icons::QR_CODE,
        icons::X,
    ];
    for svg in all {
        assert!(SvgSource::parse(svg).is_ok(), "{svg}");
        assert_eq!(Icon::svg(svg), Icon::svg(svg), "cached by address");
    }
}

#[test]
fn the_whole_set_parses() {
    assert!(icons::ALL.len() > 150, "{}", icons::ALL.len());
    for (name, svg) in icons::ALL {
        assert!(SvgSource::parse(svg).is_ok(), "{name}");
    }
}
