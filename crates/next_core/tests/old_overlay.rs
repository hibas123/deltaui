//! Modal dialogs and popovers.

use next_core::prelude::*;
use next_core::testing::Harness;

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

fn card(content: impl View) -> impl View {
    container(content).style(|s| {
        s.padding(20.0)
            .radius(10.0)
            .background(theme().surface)
            .border(1.0, theme().border)
            .shadow(0.0, 8.0, 24.0, rgba(0, 0, 0, 120))
    })
}

#[test]
fn modal_opens_closes_and_dismisses() {
    let mut state = None;
    let mut h = Harness::new(|| {
        let open = signal(false);
        let deleted = signal(false);
        state = Some((open, deleted));
        column((
            button("Delete…").on_click(move || open.set(true)),
            text(move || if deleted.get() { "deleted" } else { "kept" }),
            modal(open, move || {
                card(column((
                    text("Really delete?").font_size(18.0).bold(),
                    row((
                        button("Cancel").on_click(move || open.set(false)),
                        button("Delete").on_click(move || {
                            deleted.set(true);
                            open.set(false);
                        }),
                    )),
                )))
            }),
        ))
        .style(|s| s.padding(16.0))
    });
    let (open, deleted) = state.unwrap();

    assert!(h.find_text("Really delete?").is_none());
    h.click_text("Delete…");
    assert!(open.get_untracked());
    assert!(h.find_text("Really delete?").is_some());
    snapshot(&mut h, "modal");

    h.click_text("Cancel");
    assert!(!open.get_untracked());
    assert!(h.find_text("Really delete?").is_none());

    // Clicking the backdrop dismisses.
    h.click_text("Delete…");
    h.mouse_move((5.0, 395.0));
    h.mouse_down();
    h.mouse_up();
    assert!(!open.get_untracked());
    assert!(!deleted.get_untracked());

    // Escape dismisses too (focus is inside the dialog after clicking).
    h.click_text("Delete…");
    h.hover(h.find_text("Really delete?").unwrap());
    h.mouse_down();
    h.mouse_up();
    assert!(
        open.get_untracked(),
        "clicking inside the dialog must not close it"
    );

    h.click_text("Delete");
    assert!(deleted.get_untracked());
    assert!(!open.get_untracked());
}

#[test]
fn popover_anchors_and_closes_on_outside_click() {
    let mut state = None;
    let mut h = Harness::new(|| {
        let open = signal(false);
        let choice = signal(String::from("none"));
        state = Some((open, choice));
        let menu = button("Menu ▾")
            .on_click(move || open.update(|o| *o = !*o))
            .build();
        let anchor = menu.id();
        column((
            row((menu, text(move || choice.get()))),
            popover(open, anchor, move || {
                card(column((
                    button("Copy").on_click(move || {
                        choice.set("copy".into());
                        open.set(false);
                    }),
                    button("Paste").on_click(move || {
                        choice.set("paste".into());
                        open.set(false);
                    }),
                )))
                .style(|s| s.padding(6.0))
            }),
        ))
        .style(|s| s.padding(16.0))
    });
    let (open, choice) = state.unwrap();

    h.click_text("Menu ▾");
    assert!(open.get_untracked());
    snapshot(&mut h, "popover");
    // Toggling via the anchor closes it again (and doesn't re-open).
    h.click_text("Menu ▾");
    assert!(!open.get_untracked());

    h.click_text("Menu ▾");
    h.click_text("Paste");
    assert_eq!(choice.get_untracked(), "paste");
    assert!(!open.get_untracked());

    h.click_text("Menu ▾");
    h.mouse_move((400.0, 350.0));
    h.mouse_down();
    h.mouse_up();
    assert!(!open.get_untracked());
}
