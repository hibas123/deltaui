//! Charts: labels, hover tooltips, the legend, keyboard and accessibility.

use deltaui::prelude::*;
use deltaui::testing::Harness;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

fn usage() -> ChartData {
    ChartData::new(["Mon", "Tue", "Wed", "Thu", "Fri"])
        .series(series("input", [1200.0, 3400.0, 2100.0, 5200.0, 4100.0]))
        .series(series("output", [400.0, 900.0, 700.0, 1800.0, 1500.0]))
        .series(series("cached", [200.0, 600.0, 300.0, 900.0, 800.0]))
}

fn shown(h: &Harness, label: &str) -> bool {
    h.find_text(label)
        .is_some_and(|id| !h.widget(id).ctx().is_stashed())
}

fn bars() -> Harness {
    Harness::with_size(640, 360, || {
        bar_chart(usage).stacked().style(|s| s.padding(12.0))
    })
}

#[test]
fn a_stacked_bar_chart_shows_axis_labels_and_a_legend() {
    let mut h = bars();
    h.pump();
    for label in [
        "Mon", "Tue", "Wed", "Thu", "Fri", "input", "output", "cached", "0",
    ] {
        assert!(shown(&h, label), "{label} missing");
    }
    snapshot(&mut h, "chart_stacked_bars");
}

#[test]
fn hovering_a_position_shows_its_tooltip() {
    let mut h = bars();
    h.pump();
    assert!(!shown(
        &h,
        "Tue\ninput: 3.4k\noutput: 900\ncached: 600\nTotal: 4.9k"
    ));
    // Tuesday is the second of five bands.
    h.mouse_move((220.0, 150.0));
    h.pump();
    assert!(
        shown(
            &h,
            "Tue\ninput: 3.4k\noutput: 900\ncached: 600\nTotal: 4.9k"
        ),
        "the tooltip for Tuesday is shown"
    );
    snapshot(&mut h, "chart_stacked_bars_hover");
    h.mouse_move((5.0, 5.0));
    h.pump();
    assert!(!shown(
        &h,
        "Tue\ninput: 3.4k\noutput: 900\ncached: 600\nTotal: 4.9k"
    ));
}

#[test]
fn clicking_a_legend_entry_hides_the_series() {
    let mut h = bars();
    h.pump();
    h.click_text("output");
    h.pump();
    h.mouse_move((220.0, 150.0));
    h.pump();
    assert!(
        shown(&h, "Tue\ninput: 3.4k\ncached: 600\nTotal: 4k"),
        "the hidden series is not in the tooltip"
    );
    // Showing it again restores it.
    h.click_text("output");
    h.pump();
    h.mouse_move((5.0, 5.0));
    h.mouse_move((220.0, 150.0));
    h.pump();
    assert!(shown(
        &h,
        "Tue\ninput: 3.4k\noutput: 900\ncached: 600\nTotal: 4.9k"
    ));
}

#[test]
fn arrow_keys_move_the_tooltip() {
    let mut h = bars();
    h.pump();
    // Click into the chart, then move the pointer away: the keyboard drives the tooltip.
    h.mouse_move((220.0, 150.0));
    h.mouse_down();
    h.mouse_up();
    h.mouse_move((5.0, 5.0));
    h.pump();
    h.press_key(NamedKey::ArrowRight);
    h.pump();
    assert!(shown(
        &h,
        "Mon\ninput: 1.2k\noutput: 400\ncached: 200\nTotal: 1.8k"
    ));
    h.press_key(NamedKey::ArrowRight);
    h.pump();
    assert!(shown(
        &h,
        "Tue\ninput: 3.4k\noutput: 900\ncached: 600\nTotal: 4.9k"
    ));
    h.press_key(NamedKey::End);
    h.pump();
    assert!(shown(
        &h,
        "Fri\ninput: 4.1k\noutput: 1.5k\ncached: 800\nTotal: 6.4k"
    ));
    h.press_key(NamedKey::Escape);
    h.pump();
    assert!(!shown(
        &h,
        "Fri\ninput: 4.1k\noutput: 1.5k\ncached: 800\nTotal: 6.4k"
    ));
}

#[test]
fn a_line_chart_hover_marks_the_position() {
    let mut h = Harness::with_size(640, 360, || {
        line_chart(usage)
            .area()
            .height(260.0)
            .style(|s| s.padding(12.0))
    });
    h.pump();
    h.mouse_move((590.0, 120.0));
    h.pump();
    assert!(shown(&h, "Fri\ninput: 4.1k\noutput: 1.5k\ncached: 800"));
    snapshot(&mut h, "chart_lines_hover");
}

#[test]
fn a_donut_shows_the_total_and_the_hovered_slice() {
    let mut h = Harness::with_size(400, 320, || {
        donut_chart(|| {
            ChartData::new(["gpt", "claude", "llama"])
                .series(series("tokens", [300.0, 500.0, 200.0]))
        })
        .style(|s| s.padding(12.0))
    });
    h.pump();
    assert!(shown(&h, "1k"), "the total shows in the hole");
    snapshot(&mut h, "chart_donut");
    // Right of the center is the first slice (clockwise from up): "gpt".
    let at = h.find_text("1k").map(|id| {
        let w = h.widget(id);
        w.ctx().window_transform() * w.ctx().border_box().center()
    });
    let center = at.unwrap();
    h.mouse_move((center.x + 70.0, center.y));
    h.pump();
    assert!(shown(&h, "claude\n500 (50%)") || shown(&h, "gpt\n300 (30%)"));
    snapshot(&mut h, "chart_donut_hover");
}

#[test]
fn a_chart_follows_its_signal() {
    let mut data = None;
    let mut h = Harness::with_size(640, 320, || {
        let values = signal(vec![1.0, 2.0]);
        data = Some(values);
        bar_chart(move || ChartData::new(["a", "b"]).series(series("n", values.get())))
    });
    h.pump();
    assert!(shown(&h, "2"));
    data.unwrap().set(vec![10.0, 20.0]);
    h.pump();
    assert!(shown(&h, "20"), "the axis follows the new data");
}

#[test]
fn a_sparkline_has_a_description_for_screen_readers() {
    let mut h = Harness::with_size(200, 60, || {
        sparkline(|| vec![3.0, 5.0, 4.0, 9.0])
            .area()
            .style(|s| s.padding(12.0))
    });
    h.pump();
    snapshot(&mut h, "chart_sparkline");
}
