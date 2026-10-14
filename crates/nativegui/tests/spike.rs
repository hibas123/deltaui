//! Headless end-to-end tests of the reactive layer driving real Masonry widgets.

use std::time::{Duration, Instant};

use masonry::core::{NewWidget, Widget, WidgetId, WidgetMut};
use masonry::testing::TestHarness;
use masonry::theme::default_property_set;
use masonry::widgets::{Label, Passthrough, TextInput};
use nativegui::bridge::{self, WidgetTree};
use nativegui::Element;
use nativegui::prelude::*;
use nativegui::reactive::{has_pending_work, run_tasks};

struct Harness {
    inner: TestHarness<Passthrough>,
    _owner: Owner,
}

struct Tree<'a>(&'a mut TestHarness<Passthrough>);

impl WidgetTree for Tree<'_> {
    fn has_widget(&self, id: WidgetId) -> bool {
        self.0.try_get_widget(id).is_some()
    }

    fn edit_widget(&mut self, id: WidgetId, f: Box<dyn FnOnce(WidgetMut<'_, dyn Widget>) + '_>) {
        self.0.edit_widget_with_id(id, f);
    }
}

impl Harness {
    fn new(view: impl FnOnce() -> Element) -> Self {
        let owner = Owner::new_root();
        let element = owner.with(view);
        let root = NewWidget::new(Passthrough::new(element.widget));
        let inner = TestHarness::create_with_size(default_property_set(), root, (480, 400));
        let mut harness = Self { inner, _owner: owner };
        harness.pump();
        harness
    }

    /// Routes actions to handlers, runs async tasks and applies widget ops until idle.
    fn pump(&mut self) {
        loop {
            let mut progressed = false;
            while let Some((action, id)) = self.inner.pop_action_erased() {
                bridge::dispatch_action(id, &*action);
                progressed = true;
            }
            run_tasks();
            if bridge::has_pending_ops() {
                bridge::apply_ops(&mut Tree(&mut self.inner));
                progressed = true;
            }
            if !progressed && !has_pending_work() {
                break;
            }
        }
    }

    fn click(&mut self, id: WidgetId) {
        self.inner.mouse_click_on(id, None);
        self.pump();
    }

    fn label(&self, id: WidgetId) -> String {
        self.inner.get_widget_with_id(id).downcast::<Label>().unwrap().inner().text().to_string()
    }

    fn is_disabled(&self, id: WidgetId) -> bool {
        self.inner.get_widget_with_id(id).ctx().is_disabled()
    }

    /// Texts of all labels below `id`, in tree order.
    fn labels_below(&mut self, id: WidgetId) -> Vec<String> {
        fn collect(widget: masonry::core::WidgetRef<'_, dyn Widget>, out: &mut Vec<String>) {
            if let Some(label) = widget.downcast::<Label>() {
                out.push(label.inner().text().to_string());
            }
            for child in widget.children() {
                collect(child, out);
            }
        }
        let mut out = Vec::new();
        collect(self.inner.get_widget_with_id(id), &mut out);
        out
    }

    fn snapshot(&mut self, name: &str) {
        let dir = std::env::var("SNAPSHOT_DIR").unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
        std::fs::create_dir_all(&dir).unwrap();
        self.inner.render().save(format!("{dir}/{name}.png")).unwrap();
    }
}

#[test]
fn counter_updates_only_what_changed() {
    let mut ids = None;
    let mut h = Harness::new(|| {
        let count = signal(0);
        let big = memo(move || count.get() >= 3);
        let label = text(move || format!("Count: {}", count.get())).size(28.0).build();
        let plus = button("+").on_click(move || count.update(|c| *c += 1)).build();
        let reset = button("Reset")
            .on_click(move || count.set(0))
            .disabled(move || count.get() == 0)
            .build();
        let hint = show(move || big.get(), || text("big!")).build();
        ids = Some((label.id(), plus.id(), reset.id(), hint.id()));
        column((label, row((plus, reset)).style(|s| s.gap(8.0)), hint))
            .style(move |s| s.padding(16.0).gap(12.0).border(2.0, if big.get() { rgb(239, 68, 68) } else { rgb(80, 80, 90) }))
            .build()
    });
    let (label, plus, reset, hint) = ids.unwrap();

    assert_eq!(h.label(label), "Count: 0");
    assert!(h.is_disabled(reset));
    assert!(h.labels_below(hint).is_empty());
    h.snapshot("counter_0");

    h.click(plus);
    h.click(plus);
    assert_eq!(h.label(label), "Count: 2");
    assert!(!h.is_disabled(reset));

    h.click(plus);
    assert_eq!(h.labels_below(hint), ["big!"]);
    h.snapshot("counter_3");

    h.click(reset);
    assert_eq!(h.label(label), "Count: 0");
    assert!(h.labels_below(hint).is_empty());
}

#[test]
fn keyed_list_keeps_and_reorders_items() {
    let mut list_id = None;
    let mut buttons = None;
    let renders = std::rc::Rc::new(std::cell::Cell::new(0));
    let r = renders.clone();
    let mut h = Harness::new(|| {
        let items = signal(vec![1, 2, 3]);
        let list = for_each(
            move || items.get(),
            |n| *n,
            move |n| {
                r.set(r.get() + 1);
                text(format!("item {n}"))
            },
        )
        .build();
        let reverse = button("reverse").on_click(move || items.update(|l| l.reverse())).build();
        let push = button("push").on_click(move || items.update(|l| l.push(l.len() as i32 + 1))).build();
        let pop_front = button("pop").on_click(move || items.update(|l| { l.remove(0); })).build();
        list_id = Some(list.id());
        buttons = Some((reverse.id(), push.id(), pop_front.id()));
        column((list, row((reverse, push, pop_front)))).build()
    });
    let (reverse, push, pop_front) = buttons.unwrap();
    let list_id = list_id.unwrap();

    assert_eq!(h.labels_below(list_id), ["item 1", "item 2", "item 3"]);
    h.click(reverse);
    assert_eq!(h.labels_below(list_id), ["item 3", "item 2", "item 1"]);
    h.click(push);
    assert_eq!(h.labels_below(list_id), ["item 3", "item 2", "item 1", "item 4"]);
    h.click(pop_front);
    assert_eq!(h.labels_below(list_id), ["item 2", "item 1", "item 4"]);
    // 3 initial + 1 pushed: reordering and removing never re-renders existing items.
    assert_eq!(renders.get(), 4);
}

#[test]
fn text_input_and_checkbox_are_two_way_bound() {
    let mut ids = None;
    let mut signals = None;
    let mut h = Harness::new(|| {
        let draft = signal(String::new());
        let done = signal(false);
        signals = Some((draft, done));
        let input = text_input(draft).placeholder("type here").build();
        let echo = text(move || format!("draft = {:?}", draft.get())).build();
        let check = checkbox(done, move || if done.get() { "done" } else { "open" }).build();
        let clear = button("clear").on_click(move || draft.set(String::new())).build();
        ids = Some((input.id(), echo.id(), check.id(), clear.id()));
        column((input, echo, check, clear)).style(|s| s.padding(16.0).gap(8.0)).build()
    });
    let (input, echo, check, clear) = ids.unwrap();
    let (draft, done) = signals.unwrap();

    // Keyboard focus goes to the text area inside the TextInput (as a click would do).
    let area = h.inner.get_widget_with_id(input).downcast::<TextInput>().unwrap().inner().area_pod().id();
    h.inner.focus_on(Some(area));
    h.inner.keyboard_type_chars("hello");
    h.pump();
    assert_eq!(draft.get_untracked(), "hello");
    assert_eq!(h.label(echo), "draft = \"hello\"");

    h.click(check);
    assert!(done.get_untracked());
    h.snapshot("form");

    // Signal → widget direction.
    h.click(clear);
    assert_eq!(h.label(echo), "draft = \"\"");
    assert!(h.labels_below(input).iter().any(|l| l == "type here"));
}

#[test]
fn resource_loads_asynchronously_and_cancels_stale_fetches() {
    let mut ids = None;
    let mut h = Harness::new(|| {
        let id = signal(1u32);
        let user = resource(
            move || id.get(),
            |id| unblock(move || {
                std::thread::sleep(Duration::from_millis(50));
                format!("user {id}")
            }),
        );
        let label = text(move || match user.get() {
            None => "loading".to_string(),
            Some(name) if user.loading() => format!("{name} (refreshing)"),
            Some(name) => name,
        })
        .build();
        let next = button("next").on_click(move || id.update(|i| *i += 1)).build();
        ids = Some((label.id(), next.id()));
        column((label, next)).build()
    });
    let (label, next) = ids.unwrap();

    let wait_for = |h: &mut Harness, expected: &str| {
        let start = Instant::now();
        while h.label(label) != expected {
            assert!(start.elapsed() < Duration::from_secs(5), "timed out waiting for {expected:?}, got {:?}", h.label(label));
            std::thread::sleep(Duration::from_millis(5));
            h.pump();
        }
    };

    assert_eq!(h.label(label), "loading");
    wait_for(&mut h, "user 1");
    h.click(next);
    h.click(next);
    assert_eq!(h.label(label), "user 1 (refreshing)");
    // The fetch for id 2 was cancelled; we go straight to 3.
    wait_for(&mut h, "user 3");
}
