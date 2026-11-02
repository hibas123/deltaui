//! A `.style(..)` on a widget that brings a look of its own: the user's values win, and still
//! win after the theme changes.

use next_core::masonry::core::{WidgetId, WidgetRef};
use next_core::masonry::peniko::Color;
use next_core::masonry::properties::Background;
use next_core::prelude::*;
use next_core::testing::Harness;
use next_core::{Theme, set_theme};

const MARK: Color = Color::from_rgb8(255, 0, 255);

fn marked(widget: WidgetRef<'_, dyn next_core::masonry::core::Widget>, out: &mut Vec<WidgetId>) {
    if matches!(widget.get_prop::<Background>(), Background::Color(c) if *c == MARK) {
        out.push(widget.id());
    }
    for child in widget.children() {
        marked(child, out);
    }
}

fn count(h: &Harness) -> usize {
    let mut out = Vec::new();
    for root in h.layer_roots() {
        marked(h.widget(root), &mut out);
    }
    out.len()
}

fn survives<V: View + 'static>(name: &str, make: impl FnOnce() -> V) {
    set_theme(Theme::light());
    let mut h = Harness::with_size(600, 400, || column((make(),)).style(|s| s.padding(8.0)));
    h.pump();
    let first = count(&h);
    for theme in [Theme::dark(), Theme::cybercore(), Theme::light()] {
        set_theme(theme);
        h.pump();
        h.pump();
        let now = count(&h);
        assert_eq!(
            now, first,
            "{name}: the user's background after a theme change"
        );
    }
    assert_eq!(first, 1, "{name}: the user's background is applied once");
    set_theme(Theme::dark());
}

macro_rules! cases {
    ($($name:ident => $view:expr;)*) => {$(
        #[test]
        fn $name() {
            survives(stringify!($name), || $view.style(|s| s.background(MARK)));
        }
    )*};
}

cases! {
    card_keeps_the_user_style => card(text("x"));
    chip_keeps_the_user_style => chip("rust");
    banner_keeps_the_user_style => banner(BannerKind::Info, "hello");
    toolbar_keeps_the_user_style => toolbar();
    segmented_keeps_the_user_style => segmented(signal(1), [(1, "a"), (2, "b")]);
    accordion_keeps_the_user_style => accordion(signal(None)).section("a", || text("b"));
    terminal_keeps_the_user_style => terminal(Vec::new);
    search_field_keeps_the_user_style => search_field(signal(String::new()));
    password_input_keeps_the_user_style => password_input(signal(String::new()));
    tabs_keeps_the_user_style => tabs(signal(0)).tab(0, "a", || text("b"));
    sidebar_keeps_the_user_style => sidebar(signal(0)).item(0, Icon::Check, "a");
    calendar_keeps_the_user_style => calendar(signal(None));
    date_picker_keeps_the_user_style => date_picker(signal(None));
    color_picker_keeps_the_user_style => color_picker(signal(Color::from_rgb8(10, 20, 30)));
    avatar_keeps_the_user_style => avatar("Ada Lovelace");
    avatar_group_keeps_the_user_style => avatar_group(["Ada", "Grace"], 3);
    circular_progress_keeps_the_user_style => circular_progress(|| Some(0.5));
    badged_keeps_the_user_style => badged(text("x"));
    combobox_keeps_the_user_style => combobox(signal(String::new()), |_| Vec::new());
    field_keeps_the_user_style => field("Name", text_input(signal(String::new())));
    carousel_keeps_the_user_style => carousel(2, |i| text(format!("{i}")));
    tree_keeps_the_user_style => tree(|| vec![1], |_| Vec::new(), |n: &i32| text(format!("{n}")));
    menu_bar_keeps_the_user_style => menu_bar();
    button_keeps_the_user_style => button("x");
    text_input_keeps_the_user_style => text_input(signal(String::new()));
    checkbox_keeps_the_user_style => checkbox(signal(false), "c");
    progress_keeps_the_user_style => progress(|| Some(0.5));
    dropdown_keeps_the_user_style => dropdown(signal(1), [(1, "a"), (2, "b")]);
}
