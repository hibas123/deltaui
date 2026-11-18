//! Motion: transitions, enter and exit looks, reduced motion.

use super::*;
use deltaui::{Transition, motion_tween, reduced_motion};

pub fn motion() -> impl View {
    let reduced = reduced_motion();
    page(
        "Motion",
        "State changes move instead of snapping: every style with hover, press or focus states \
         fades over the theme's motion.state, styles can ask for a transition of their own, and \
         nodes can come in and go out. With reduced motion everything snaps.",
        column((
            card(
                row((
                    switch(reduced),
                    text("Reduced motion (the system setting where the platform reports it)")
                        .wrap(),
                ))
                .style(|s| s.gap(10.0)),
            ),
            states(),
            transition(),
            presence(),
            tween(),
        ))
        .style(|s| s.gap(14.0).fill_width()),
    )
}

fn section(title: &'static str, note: &'static str, body: impl IntoChild) -> impl View {
    card(
        column((
            text(title).bold(),
            text(note).wrap().style(|s| s.color(theme().text_muted)),
            body.into_child(),
        ))
        .style(|s| s.gap(10.0)),
    )
}

/// The built-in widgets with their default motion.
fn states() -> impl View {
    let on = signal(true);
    let checked = signal(false);
    let choice = signal(0);
    section(
        "Built-in widgets",
        "Hover and press the buttons; switch, check and choose.",
        column((
            wrap((
                // A hover you can see: the accent color, a little lift, faded in over 300 ms
                // (the theme's own hover is deliberately quieter).
                button("Hover me").style(|s| {
                    let t = theme();
                    s.transition(Transition::new(
                        std::time::Duration::from_millis(300),
                        deltaui::reactive::Easing::EaseInOut,
                    ))
                    .when_hovered(|s| {
                        s.background(t.accent)
                            .border_color(t.accent)
                            .color(t.on_accent)
                            .scale(1.06)
                            .shadow(0.0, 6.0, 16.0, t.accent.with_alpha(0.4))
                    })
                }),
                button("Primary").style(primary_style),
                switch(on),
                checkbox(checked, "Check"),
            ))
            .gap(12.0)
            .center_items(),
            radio_group(choice, [(0, "One"), (1, "Two"), (2, "Three")]).horizontal(),
            collapsible("Collapsible", text("The body fades in and out.")).collapsed(true),
        ))
        .style(|s| s.gap(12.0)),
    )
}

/// A style that reads a signal, with a transition of its own.
fn transition() -> impl View {
    let big = signal(false);
    section(
        "Style transitions",
        "One style closure, two looks: color, corner radius, scale and shadow move over 400 ms.",
        row((
            button("Toggle").on_click(move || big.update(|b| *b = !*b)),
            container(empty()).style(move |s| {
                let t = theme();
                let s = s.size(64.0, 64.0).transition(Transition::new(
                    std::time::Duration::from_millis(400),
                    deltaui::reactive::Easing::EaseInOut,
                ));
                if big.get() {
                    s.background(t.accent)
                        .radius(32.0)
                        .scale(1.2)
                        .rotate(0.4)
                        .shadow(0.0, 8.0, 24.0, t.accent.with_alpha(0.5))
                } else {
                    s.background(t.control_active).radius(6.0)
                }
            }),
        ))
        .style(|s| s.gap(32.0)),
    )
}

/// Rows that come in and go out.
fn presence() -> impl View {
    let next = signal(4u32);
    let rows = signal(vec![1u32, 2, 3]);
    let open = signal(false);
    section(
        "Enter and exit",
        "New rows slide in, removed ones fade out where they were. Dialogs, menus and toasts \
         fade the same way.",
        column((
            wrap((
                button("Add").on_click(move || {
                    let n = next.get();
                    next.set(n + 1);
                    rows.update(|r| r.insert(0, n));
                }),
                button("Remove last").on_click(move || {
                    rows.update(|r| {
                        r.pop();
                    })
                }),
                button("Toast").on_click(|| deltaui::toast("Toasts slide in and fade out")),
                button("Dialog").on_click(move || open.set(true)),
            ))
            .gap(8.0),
            for_each(
                move || rows.get(),
                |r| *r,
                move |r| {
                    row((
                        text(format!("Row {r}")),
                        spacer(),
                        button("Remove").on_click(move || rows.update(|v| v.retain(|x| *x != r))),
                    ))
                    .style(|s| {
                        let t = theme();
                        s.padding_xy(12.0, 6.0)
                            .background(t.control)
                            .rounded()
                            .enter(|s| s.opacity(0.0).translate(-24.0, 0.0))
                            .exit(|s| s.opacity(0.0).scale(0.95))
                            .transition(t.motion.movement)
                    })
                },
            ),
            modal(open, move || {
                card(
                    column((
                        text("A dialog").bold(),
                        text("It faded in; closing fades it out."),
                        button("Close").on_click(move || open.set(false)),
                    ))
                    .style(|s| s.gap(10.0)),
                )
            }),
        ))
        .style(|s| s.gap(8.0).fill_width()),
    )
}

/// Values a style can't animate by itself: a size.
fn tween() -> impl View {
    let wide = signal(false);
    let width = motion_tween(
        || theme().motion.movement,
        move || if wide.get() { 280.0 } else { 80.0 },
    );
    section(
        "motion_tween",
        "A value that follows its target over a theme token (here the bar's width).",
        // The bar moves under the button when it grows past the room beside it.
        wrap((
            button("Grow / shrink").on_click(move || wide.update(|w| *w = !*w)),
            container(empty()).style(move |s| {
                s.size(width.get(), 16.0)
                    .background(theme().accent)
                    .rounded_pill()
            }),
        ))
        .style(|s| s.gap(16.0)),
    )
}
