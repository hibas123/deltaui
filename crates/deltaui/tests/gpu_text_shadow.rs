//! Text shadows without filter groups, which the GPU renderer cannot draw (DELTAUI_LIMITS.md, L20).
//! Its own test binary: the renderer capability is a process-wide switch.

use std::collections::HashSet;

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn colors(h: &mut Harness) -> usize {
    h.pump();
    h.render()
        .pixels()
        .map(|p| p.0)
        .collect::<HashSet<_>>()
        .len()
}

#[test]
fn a_text_glow_still_draws_when_the_renderer_has_no_filters() {
    deltaui::properties::set_blurred_shapes_supported(false);
    let plain = colors(&mut Harness::with_size(200, 80, || {
        text("GLOW").style(|s| s.padding(20.0))
    }));
    let glowing = colors(&mut Harness::with_size(200, 80, || {
        text("GLOW").style(|s| s.padding(20.0).text_glow(6.0, rgb(255, 0, 80)))
    }));
    assert!(
        glowing > plain,
        "{glowing} colors with the glow, {plain} without"
    );
}
