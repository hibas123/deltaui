//! Tabs: a row of tab titles and the content of the selected one.

use std::cell::Cell;
use std::rc::Rc;

use masonry::accesskit::Role;
use masonry::core::{NewWidget, WidgetId};
use nativegui_reactive::{Effect, Signal};

use crate::bridge::{self, LazyId, bind_widget};
use crate::control::dynamic;
use crate::theme::theme;
use crate::view::{AnyView, Element, IntoText, TextSource, View, ViewExt};
use crate::widgets::{
    InteractAction, InteractFlags, InteractState, InteractWidget, NavKey, column, container, empty,
    row, switcher, text,
};

/// Tabs with titles and content. `selected` is the index of the shown tab.
///
/// ```ignore
/// let tab = signal(0);
/// tabs(tab)
///     .tab("General", general_settings)
///     .tab("Network", network_settings)
/// ```
///
/// A tab's content is built the first time it's shown and kept afterwards (switching back
/// keeps scroll positions and input). Arrow keys, Home and End move between the tabs.
pub fn tabs(selected: Signal<usize>) -> TabsView {
    TabsView {
        selected,
        tabs: Vec::new(),
    }
}

/// Tabs; see [`tabs`].
pub struct TabsView {
    selected: Signal<usize>,
    tabs: Vec<(TextSource, Box<dyn FnOnce() -> AnyView>)>,
}

impl TabsView {
    /// Adds a tab. `content` runs when the tab is shown for the first time.
    pub fn tab<V: View>(
        mut self,
        title: impl IntoText,
        content: impl FnOnce() -> V + 'static,
    ) -> Self {
        self.tabs
            .push((title.into_text(), Box::new(move || content().into_any())));
        self
    }
}

impl View for TabsView {
    fn build(self) -> Element {
        let selected = self.selected;
        let count = self.tabs.len();
        let ids: Rc<Vec<Cell<Option<WidgetId>>>> =
            Rc::new((0..count).map(|_| Cell::new(None)).collect());
        let mut titles = Vec::new();
        let mut panels = Vec::new();
        for (index, (title, content)) in self.tabs.into_iter().enumerate() {
            let is_selected = move || selected.get() == index;
            let label = column((
                text(title).style(move |s| {
                    s.padding_xy(14.0, 8.0)
                        .when(!is_selected(), |s| s.color(theme().text_muted))
                }),
                container(empty()).style(move |s| {
                    s.height(2.0)
                        .fill_width()
                        .radius(1.0)
                        .when(is_selected(), |s| s.background(theme().accent))
                }),
            ))
            .build();
            let id = LazyId::new();
            let initial = bind_widget::<InteractWidget, _>(
                &id,
                move || InteractState {
                    selected: Some(is_selected()),
                    ..InteractState::default()
                },
                InteractWidget::set_state,
            );
            let widget = NewWidget::new(InteractWidget::new(
                label.widget,
                Role::Tab,
                InteractFlags {
                    focusable: true,
                    activate: true,
                    nav_keys: true,
                    ..InteractFlags::default()
                },
                initial,
            ));
            let tab_id = widget.id();
            id.set(tab_id);
            ids[index].set(Some(tab_id));
            let ids_action = ids.clone();
            bridge::on_typed_action::<InteractAction>(tab_id, move |action| {
                let target = match action {
                    InteractAction::Activate(_) => {
                        selected.set(index);
                        return;
                    }
                    InteractAction::Nav(NavKey::Left) => (index + count - 1) % count,
                    InteractAction::Nav(NavKey::Right) => (index + 1) % count,
                    InteractAction::Nav(NavKey::Home) => 0,
                    InteractAction::Nav(NavKey::End) => count - 1,
                    _ => return,
                };
                selected.set(target);
                if let Some(id) = ids_action[target].get() {
                    bridge::queue_focus(id);
                }
            });
            titles.push(
                Element::new(widget)
                    .style(|s| {
                        s.hovered(|s| s.background(theme().control_hover))
                            .radius(4.0)
                    })
                    .into_any(),
            );

            // Built on first show, then kept.
            let visited = Signal::new(false);
            Effect::new(move || {
                if selected.get() == index && !visited.get_untracked() {
                    visited.set(true);
                }
            });
            let content = Cell::new(Some(content));
            panels.push(
                dynamic(
                    move || visited.get(),
                    move |shown| match shown.then(|| content.take()).flatten() {
                        Some(content) => content(),
                        None => empty().into_any(),
                    },
                )
                .into_any(),
            );
        }

        let list = row(titles).style(|s| s.gap(2.0)).build();
        let tab_list = Element::new(NewWidget::new(InteractWidget::new(
            list.widget,
            Role::TabList,
            InteractFlags::default(),
            InteractState::default(),
        )));
        let panel = switcher(move || selected.get().min(count.saturating_sub(1)), panels).build();
        let panel = Element::new(NewWidget::new(InteractWidget::new(
            panel.widget,
            Role::TabPanel,
            InteractFlags::default(),
            InteractState::default(),
        )));
        column((
            column((tab_list, crate::widgets::divider())),
            panel.flex(1.0),
        ))
        .style(|s| s.gap(8.0))
        .build()
    }
}
