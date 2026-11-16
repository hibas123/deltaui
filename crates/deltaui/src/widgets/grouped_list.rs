//! A scrolling list in letter groups that switches to one ranked list while searching.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use deltaui_reactive::{Signal, signal};

use crate::frames::request_frame;
use crate::tree::with_tree;
use crate::view::{Element, View};
use crate::widgets::{ScrollView, column, scroll};
use crate::{NodeId, dynamic};

/// What a [`grouped_list`] shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Listing<T> {
    /// Items under letter headers, in alphabetical order.
    Grouped(Vec<(char, Vec<T>)>),
    /// One list in the given order, without headers: search results, best match first.
    Ranked(Vec<T>),
}

impl<T> Listing<T> {
    /// Without a query the items are grouped by letter ([`group_by_letter`](crate::fuzzy::group_by_letter));
    /// with one they are a single list with the best match first ([`rank`](crate::fuzzy::rank)).
    /// Grouping puts results back in alphabetical order, which would bury the best match.
    pub fn for_query(
        items: impl IntoIterator<Item = T>,
        query: &str,
        label: impl Fn(&T) -> String,
    ) -> Self {
        if query.trim().is_empty() {
            Listing::Grouped(crate::fuzzy::group_by_letter(items, label))
        } else {
            Listing::Ranked(crate::fuzzy::rank(items, query, label))
        }
    }

    /// The number of items.
    pub fn len(&self) -> usize {
        match self {
            Listing::Grouped(groups) => groups.iter().map(|(_, g)| g.len()).sum(),
            Listing::Ranked(items) => items.len(),
        }
    }

    /// There are no items.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Lets the app jump to a group and build a letter rail from [`letters`](Self::letters).
#[derive(Clone)]
pub struct GroupedListHandle {
    headers: Rc<RefCell<BTreeMap<char, NodeId>>>,
    scroller: Rc<Cell<Option<NodeId>>>,
    letters: Signal<Vec<char>>,
}

impl Default for GroupedListHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl GroupedListHandle {
    /// A handle to pass to [`grouped_list`].
    pub fn new() -> Self {
        Self {
            headers: Rc::default(),
            scroller: Rc::default(),
            letters: signal(Vec::new()),
        }
    }

    /// The letters that have a group right now (reactive); empty while the list shows
    /// [`Listing::Ranked`] results.
    pub fn letters(&self) -> Signal<Vec<char>> {
        self.letters
    }

    /// Scrolls so that the header of `letter` is at the top. Does nothing if there is none.
    pub fn jump(&self, letter: char) {
        let (Some(scroller), Some(header)) = (
            self.scroller.get(),
            self.headers.borrow().get(&letter).copied(),
        ) else {
            return;
        };
        with_tree(|t| {
            if !t.exists(scroller) || !t.exists(header) {
                return;
            }
            let offset = t.scroll_offset(scroller).1;
            let y = t.rect_of(header).y0 - t.rect_of(scroller).y0 + offset;
            t.scroll_to(scroller, 0.0, y);
            t.invalidate(scroller);
        });
        request_frame();
    }
}

/// A scrolling list in letter groups, with a header per group (`header(letter)`), that follows
/// `source` and shows [`Listing::Ranked`] results as one list without headers. Pair it with a
/// search field: `Listing::for_query(items, &query.get(), |i| i.name.clone())`.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # #[derive(Clone, PartialEq)] struct AppEntry { label: String }
/// # fn main() { let _ = {
/// # let all = signal(Vec::<AppEntry>::new());
/// # let query = signal(String::new());
/// let list = GroupedListHandle::new();
/// let view = grouped_list(
///     &list,
///     move || Listing::for_query(all.get(), &query.get(), |app| app.label.clone()),
///     |letter| text(letter.to_string()).bold(),
///     |app| text(app.label.clone()),
/// );
/// // A letter rail: `list.letters().get()` and `list.jump(letter)` on a tap.
/// # }; }
/// ```
pub fn grouped_list<T, H, V>(
    handle: &GroupedListHandle,
    source: impl Fn() -> Listing<T> + 'static,
    header: impl Fn(char) -> H + 'static,
    item: impl Fn(T) -> V + 'static,
) -> GroupedList
where
    T: Clone + PartialEq + 'static,
    H: View,
    V: View,
{
    let header = Rc::new(header);
    let item = Rc::new(item);
    let h = handle.clone();
    let content = dynamic(source, move |listing| {
        h.headers.borrow_mut().clear();
        let mut children: Vec<Element> = Vec::new();
        let mut letters = Vec::new();
        match listing {
            Listing::Ranked(items) => {
                for it in items {
                    children.push(item(it).build());
                }
            }
            Listing::Grouped(groups) => {
                for (letter, items) in groups {
                    let el = header(letter).build();
                    h.headers.borrow_mut().insert(letter, el.id());
                    letters.push(letter);
                    children.push(el);
                    for it in items {
                        children.push(item(it).build());
                    }
                }
            }
        }
        if h.letters.get_untracked() != letters {
            h.letters.set(letters);
        }
        column(children).style(|s| s.fill_width())
    });
    GroupedList {
        mods: Default::default(),
        handle: handle.clone(),
        scroll: scroll(content),
    }
}

/// See [`grouped_list`].
pub struct GroupedList {
    handle: GroupedListHandle,
    scroll: ScrollView,
    mods: crate::view::Mods,
}

impl GroupedList {
    /// Pull-to-refresh, like [`ScrollView::pull_to_refresh`].
    pub fn pull_to_refresh(
        mut self,
        on_refresh: impl FnMut() + 'static,
        refreshing: impl deltaui_reactive::IntoReactive<bool> + 'static,
    ) -> Self {
        let refreshing = deltaui_reactive::IntoReactive::into_reactive(refreshing).into_fn();
        self.scroll = self.scroll.pull_to_refresh(on_refresh, refreshing);
        self
    }
}

impl crate::view::Widget for GroupedList {
    fn build_node(self) -> Element {
        let element = self.scroll.build();
        self.handle.scroller.set(Some(element.id()));
        element
    }

    fn mods(&mut self) -> &mut crate::view::Mods {
        &mut self.mods
    }
}
crate::view::modifiers!(widget GroupedList);
