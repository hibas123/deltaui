//! Color picker, skeleton, avatar, progress variants, badges, timeline, carousel and
//! image viewer.

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

fn window_rect(h: &Harness, id: deltaui::NodeId) -> kurbo::Rect {
    let w = h.widget(id);
    w.ctx()
        .window_transform()
        .transform_rect_bbox(w.ctx().border_box())
}

fn gradient_image() -> ImageSource {
    let (w, h) = (64u32, 48u32);
    let mut pixels = Vec::new();
    for y in 0..h {
        for x in 0..w {
            pixels.extend([(x * 4) as u8, (y * 5) as u8, 160, 255]);
        }
    }
    ImageSource::from_rgba8(w, h, pixels)
}

#[test]
fn color_picker_area_hex_and_outside_changes() {
    let mut state = None;
    let mut h = Harness::with_size(320, 420, || {
        let color = signal(rgb(255, 0, 0));
        state = Some(color);
        column((color_picker(color)
            .alpha()
            .swatches([rgb(34, 197, 94), rgb(59, 130, 246)]),))
        .style(|s| s.padding(16.0))
    });
    let color = state.unwrap();
    snapshot(&mut h, "color_picker");
    // The saturation/brightness area is the first canvas.
    let canvases = h.canvases();
    let area = window_rect(&h, canvases[0]);
    // Pure red at the top-right corner; dragging to the left edge removes the saturation.
    h.drag(
        (area.x1 - 1.0, area.y0 + 1.0),
        (area.x0 + 1.0, area.y0 + 1.0),
        6,
    );
    let c = color.get_untracked().to_rgba8();
    assert!(
        c.r > 240 && c.g > 240 && c.b > 240,
        "white at top-left: {c:?}"
    );
    // Typing a hex color moves the picker.
    let hex = h.inputs()[0];
    h.focus(hex);
    h.press_char("a", Modifiers::CONTROL);
    h.type_text("#336699");
    assert_eq!(color.get_untracked().to_rgba8().r, 0x33);
    assert_eq!(color.get_untracked().to_rgba8().b, 0x99);
    // A swatch click sets the color; an outside change updates the hex field.
    color.set(rgb(10, 20, 30));
    h.pump();
    let shown = h
        .inputs()
        .into_iter()
        .map(|id| h.input_text(id))
        .collect::<Vec<_>>();
    assert!(shown.iter().any(|t| t == "#0A141E"), "{shown:?}");
}

#[test]
fn badges_count_and_dot() {
    let mut state = None;
    let mut h = Harness::with_size(260, 120, || {
        let unread = signal(0u32);
        let dot = signal(false);
        state = Some((unread, dot));
        row((
            badged(button("Inbox")).count(move || unread.get()),
            badged(button("Sync")).dot(move || dot.get()),
        ))
        .style(|s| s.padding(16.0).gap(24.0))
    });
    let (unread, dot) = state.unwrap();
    assert!(h.find_text("0").is_none(), "hidden at zero");
    unread.set(7);
    dot.set(true);
    h.pump();
    assert!(h.find_text("7").is_some());
    snapshot(&mut h, "badges");
    unread.set(250);
    h.pump();
    assert!(h.find_text("99+").is_some(), "capped");
}

#[test]
fn overlapping_avatars_have_centered_rings() {
    let panel = rgb(240, 120, 0);
    let mut h = Harness::with_size(100, 64, move || {
        container(avatar_group(["Ada L", "Grace H"], 2))
            .style(move |s| s.padding(12.0).background(panel))
    });
    let image = h.render();
    let x = 50; // Padding (12), rounded overlap step (22), and radius (16).
    let panel = panel.to_rgba8().to_u8_array();
    let column: Vec<_> = (0..image.height())
        .map(|y| image.get_pixel(x, y).0)
        .collect();
    let top = column.iter().position(|&pixel| pixel != panel).unwrap();
    let bottom = column.iter().rposition(|&pixel| pixel != panel).unwrap();
    assert_eq!(bottom - top + 1, 32, "the ring contains the avatar");
    assert_eq!(column[top], column[bottom], "the ring surrounds the face");
    assert_eq!(column[top + 1], column[bottom - 1], "the ring is even");
    assert_ne!(
        column[top],
        column[top + 2],
        "the face starts inside the ring"
    );
    assert_eq!(column[top + 2], column[bottom - 2], "the face is centered");
}

#[test]
fn progress_skeleton_avatar_timeline() {
    let mut h = Harness::with_size(520, 620, || {
        let steps = signal(2usize);
        column((
            row((
                circular_progress(|| Some(0.42)).label(),
                circular_progress(|| None),
                segmented_progress(move || steps.get(), 5).style(|s| s.width(160.0)),
            ))
            .style(|s| s.gap(20.0)),
            row((
                skeleton_circle(40.0),
                column((
                    skeleton().width(160.0),
                    skeleton().width(110.0).height(12.0),
                ))
                .style(|s| s.gap(8.0)),
            ))
            .style(|s| s.gap(12.0)),
            skeleton_text(3),
            row((
                avatar("Ada Lovelace"),
                avatar("Grace Hopper").size(48.0),
                avatar("Linus").size(24.0),
                avatar_group(["A B", "C D", "E F", "G H", "I J"], 3),
            ))
            .style(|s| s.gap(12.0)),
            timeline([
                TimelineItem::new("Order placed")
                    .time("09:12")
                    .kind(BannerKind::Success),
                TimelineItem::new("Payment failed")
                    .time("09:14")
                    .detail("Card declined, retrying")
                    .kind(BannerKind::Error),
                TimelineItem::new("Shipped")
                    .time("Yesterday")
                    .icon(Icon::Check),
            ]),
        ))
        .style(|s| s.padding(16.0).gap(20.0).width(480.0))
    });
    assert!(h.find_text("42%").is_some());
    assert!(h.find_text("AL").is_some() && h.find_text("GH").is_some());
    assert!(h.find_text("+2").is_some());
    snapshot(&mut h, "visuals_misc");
}

#[test]
fn carousel_navigation() {
    let mut state = None;
    let mut h = Harness::with_size(420, 300, || {
        let index = signal(0usize);
        state = Some(index);
        column((carousel(3, |i| text(format!("Slide {}", i + 1)))
            .index(index)
            .height(160.0),))
        .style(|s| s.padding(16.0).width(380.0))
    });
    let index = state.unwrap();
    assert!(h.find_text("Slide 1").is_some());
    snapshot(&mut h, "carousel");
    let next = h.icons();
    h.click(*next.last().unwrap());
    assert_eq!(index.get_untracked(), 1);
    assert!(h.find_text("Slide 2").is_some());
    // Arrow keys work while the carousel has the focus.
    let focus = h.interactives()[0];
    h.focus(focus);
    h.press_key(NamedKey::ArrowRight);
    assert_eq!(index.get_untracked(), 2);
    h.press_key(NamedKey::ArrowRight);
    assert_eq!(index.get_untracked(), 0, "wraps around");
    h.press_key(NamedKey::End);
    assert_eq!(index.get_untracked(), 2);
}

#[test]
fn image_viewer_zooms_and_pans() {
    let mut h = Harness::with_size(480, 360, || {
        column((image_viewer(gradient_image).style(|s| s.size(400.0, 280.0)),))
            .style(|s| s.padding(16.0))
    });
    snapshot(&mut h, "image_viewer_fit");
    h.click_text("+");
    h.click_text("+");
    snapshot(&mut h, "image_viewer_zoomed");
    // Dragging pans the zoomed image.
    let canvas = h.canvases()[0];
    let rect = window_rect(&h, canvas);
    let c = rect.center();
    h.drag((c.x, c.y), (c.x - 60.0, c.y - 20.0), 6);
    snapshot(&mut h, "image_viewer_panned");
    h.click_text("Fit");
    snapshot(&mut h, "image_viewer_reset");
}

#[test]
fn carousel_with_images_and_avatar_photo() {
    let mut h = Harness::with_size(420, 300, || {
        let photo = gradient_image();
        column((
            carousel(2, move |_| {
                let photo = photo.clone();
                image(move || photo.clone()).fit(Fit::Cover)
            })
            .height(160.0),
            avatar("Ada Lovelace").image(gradient_image()).size(48.0),
        ))
        .style(|s| s.padding(16.0).width(380.0).gap(12.0))
    });
    snapshot(&mut h, "carousel_images");
}

#[test]
fn color_preview_shows_the_color() {
    let mut h = Harness::with_size(320, 420, || {
        column((color_picker(signal(rgb(200, 30, 30))),)).style(|s| s.padding(16.0))
    });
    let canvases = h.canvases();
    let preview = window_rect(&h, *canvases.last().unwrap());
    let image = h.render();
    let px = image.get_pixel(preview.center().x as u32, preview.center().y as u32);
    assert!(px.0[0] > 150 && px.0[1] < 80, "preview is red: {px:?}");
}

#[test]
fn font_size_follows_the_theme() {
    let mut h = Harness::with_size(400, 300, || {
        column((
            text("Themed"),
            text("Fixed").font_size(20.0),
            text("Small").font_small(),
            text_area(signal(String::from("Area"))),
        ))
    });
    let height = |h: &Harness, label: &str| {
        let id = h.find_text(label).unwrap();
        h.widget(id).ctx().border_box().height()
    };
    let (themed, fixed, small) = (
        height(&h, "Themed"),
        height(&h, "Fixed"),
        height(&h, "Small"),
    );
    assert!(small < themed && themed < fixed);

    let area = h.inputs()[0];
    let area_before = h.widget(area).ctx().border_box().height();

    update_theme(|t| t.font_size = 30.0);
    h.pump();
    assert!(
        height(&h, "Themed") > themed * 1.8,
        "labels follow the theme"
    );
    assert!(
        height(&h, "Small") > small * 1.8,
        "derived sizes follow the theme"
    );
    assert_eq!(height(&h, "Fixed"), fixed, "an explicit size stays");
    // Padding and border stay as they are, so the area grows by less than the font does, and by
    // how much depends on the font's line height (1.85x with one system font, 1.75x with another).
    assert!(
        h.widget(area).ctx().border_box().height() > area_before * 1.5,
        "a text area follows the font size"
    );
    assert!(!h.all_texts().is_empty());
    update_theme(|t| t.font_size = 15.0);
}

#[test]
fn spacing_scales_control_padding() {
    let mut h = Harness::with_size(400, 300, || {
        column((button("Go"), text_input(signal(String::new()))))
    });
    let size = |h: &Harness| {
        let id = h.find_role(accesskit::Role::Button)[0];
        h.widget(id).ctx().border_box().size()
    };
    let before = size(&h);
    update_theme(|t| t.spacing = 8.0);
    h.pump();
    let after = size(&h);
    assert!(
        after.width > before.width + 20.0 && after.height > before.height + 8.0,
        "{before:?} -> {after:?}"
    );
    assert_eq!(theme().space(8.0), 16.0);
    update_theme(|t| t.spacing = 4.0);
}
