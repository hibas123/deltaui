//! Audit: behaviour checks that back individual findings. `cargo run --release --bin verify -- <case>`
//! Each case prints what happened; a panic is caught and reported, not fatal.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use deltaui::accesskit::{Action, ActionData, ActionRequest, NodeId as AkId, TreeId};
use deltaui::prelude::*;
use deltaui::testing::Harness;

fn caught<R>(name: &str, f: impl FnOnce() -> R) -> Option<R> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => Some(r),
        Err(e) => {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            println!("{name}: PANIC: {msg}");
            None
        }
    }
}

fn ctrl() -> Modifiers {
    Modifiers::CONTROL
}

/// `use_window()` and `is_compact()` inside a click handler.
fn handler_context() {
    let out: Rc<RefCell<String>> = Rc::default();
    let o = out.clone();
    let mut h = Harness::with_size(400, 300, move || {
        button("go").on_click(move || {
            let w = use_window().size().width;
            *o.borrow_mut() = format!("width {w}");
        })
    });
    let b = h.find_text("go").unwrap();
    if caught("use_window() in on_click", || h.click(b)).is_some() {
        println!("use_window() in on_click: ok ({})", out.borrow());
    }
}

/// A screen reader's SetValue on a text field.
fn a11y_set_value() {
    let mut sig = None;
    let mut h = Harness::with_size(400, 300, || {
        let v = signal("abc".to_string());
        sig = Some(v);
        text_input(v)
    });
    let input = h.inputs()[0];
    h.accessibility_action(ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: AkId(u64::from(input)),
        data: Some(ActionData::Value("xyz".into())),
    });
    println!(
        "a11y SetValue(\"xyz\") on a field holding \"abc\": value is now {:?}",
        sig.unwrap().get_untracked()
    );
}

/// Ctrl+Z after typing; caret after the value signal is set from outside.
fn editing() {
    let mut sig = None;
    let mut h = Harness::with_size(400, 300, || {
        let v = signal(String::new());
        sig = Some(v);
        text_input(v)
    });
    let v = sig.unwrap();
    let input = h.inputs()[0];
    h.focus(input);
    h.type_text("hello");
    h.press_char("z", ctrl());
    println!("type \"hello\", Ctrl+Z: value {:?}", v.get_untracked());
    v.set("hello".into());
    h.pump();
    h.press_key(NamedKey::Home);
    h.type_text("A");
    println!("Home, type \"A\": value {:?}", v.get_untracked());
    // The app normalizes the value (upper-case) while the caret is at index 1.
    v.set(v.get_untracked().to_uppercase());
    h.pump();
    h.type_text("B");
    println!(
        "app sets value to upper case, then type \"B\": value {:?} (caret was after \"A\")",
        v.get_untracked()
    );
    h.press_key(NamedKey::PageDown);
    h.press_key_with(NamedKey::ArrowLeft, Modifiers::ALT);
    println!("after PageDown / Alt+Left: value {:?}", v.get_untracked());
}

/// Duplicate keys in a keyed list.
fn duplicate_keys() {
    let mut sig = None;
    let mut h = Harness::with_size(400, 300, || {
        let items = signal(vec![1, 1, 2]);
        sig = Some(items);
        column((for_each(
            move || items.get(),
            |i| *i,
            |i| text(format!("item {i}")),
        ),))
    });
    let items = sig.unwrap();
    println!("for_each [1,1,2] shows {:?}", h.all_texts());
    caught("for_each duplicate keys update", || {
        items.set(vec![2, 1, 1, 3]);
        h.pump();
        println!("for_each → [2,1,1,3] shows {:?}", h.all_texts());
        items.set(vec![1]);
        h.pump();
        println!("for_each → [1] shows {:?}", h.all_texts());
    });
}

/// Reading a signal whose owner is gone (a task that outlives its component).
fn disposed_signal() {
    use deltaui::reactive::create_root;
    let (s, owner) = create_root(|| signal(1));
    owner.dispose();
    println!("disposed signal: try_with → {:?}", s.try_with(|v| *v));
    caught("disposed signal .get()", || s.get());
    caught("disposed signal .set()", || s.set(2));
}

/// Deeply nested containers (paint, hit test and layout recurse).
fn deep(depth: usize) {
    fn nest(d: usize) -> deltaui::AnyView {
        if d == 0 {
            text("leaf").into_any()
        } else {
            container(nest(d - 1)).into_any()
        }
    }
    let mut h = Harness::with_size(400, 300, move || nest(depth));
    h.mouse_move((10.0, 10.0));
    let img = h.render();
    println!(
        "nesting depth {depth}: ok ({}x{})",
        img.width(),
        img.height()
    );
}

/// A `window()` view in the headless harness, as a baseline for what the hosts do.
fn second_window() {
    let mut sig = None;
    let mut h = Harness::with_size(400, 300, || {
        let open = signal(false);
        sig = Some(open);
        column((
            text("main"),
            deltaui::window(open, WindowOptions::new("Second"), || text("in second")),
        ))
    });
    sig.unwrap().set(true);
    h.pump();
    println!("window(): titles after open = {:?}", h.window_titles());
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let case = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let run = |n: &str| case == "all" || case == n;
    if run("handler") {
        handler_context();
    }
    if run("setvalue") {
        a11y_set_value();
    }
    if run("editing") {
        editing();
    }
    if run("dupkeys") {
        duplicate_keys();
    }
    if run("disposed") {
        disposed_signal();
    }
    if run("window") {
        second_window();
    }
    if let Some(d) = case.strip_prefix("deep=") {
        deep(d.parse().unwrap());
    }
}
