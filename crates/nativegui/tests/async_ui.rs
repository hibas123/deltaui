//! Suspense, timers and animations in the UI.

use nativegui::prelude::*;
use nativegui::testing::Harness;

#[test]
fn suspense_shows_fallback_until_loaded() {
    let mut h = Harness::new(|| {
        suspense(
            || text("Loading…"),
            || {
                let user = resource(
                    || (),
                    |_| async {
                        sleep(Duration::from_millis(30)).await;
                        "Ada".to_string()
                    },
                );
                text(move || format!("Hello {}", user.get().unwrap_or_default()))
            },
        )
    });
    let loading = h.find_text("Loading…").unwrap();
    assert!(!h.widget(loading).ctx().is_stashed());
    h.pump_until(Duration::from_secs(2), |h| {
        h.find_text("Hello Ada").is_some()
    });
    let content = h.find_text("Hello Ada").unwrap();
    h.pump_until(Duration::from_secs(1), |h| {
        !h.widget(content).ctx().is_stashed()
    });
    assert!(h.widget(loading).ctx().is_stashed());
}

#[test]
fn tweened_style_animates() {
    use masonry::properties::Dimensions;
    let mut ids = None;
    let mut h = Harness::new(|| {
        let open = signal(false);
        let width = tween(Duration::from_millis(60), Easing::EaseInOut, move || {
            if open.get() { 200.0 } else { 20.0 }
        });
        let bar = container(empty())
            .style(move |s| s.size(width.get(), 10.0).background(theme().accent))
            .build();
        ids = Some((open, bar.id()));
        column((bar,))
    });
    let (open, bar) = ids.unwrap();
    let width = |h: &Harness| match h
        .property::<Dimensions>(bar)
        .dim(masonry::kurbo::Axis::Horizontal)
    {
        masonry::layout::Dim::Fixed(l) => l.get(),
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(width(&h), 20.0);
    open.set(true);
    let mut intermediate = false;
    h.pump_until(Duration::from_secs(2), |h| {
        let w = width(h);
        intermediate |= w > 20.0 && w < 200.0;
        w == 200.0
    });
    assert!(
        intermediate,
        "the width should pass through intermediate values"
    );
}
