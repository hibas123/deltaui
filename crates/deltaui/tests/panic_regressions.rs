//! Lifetime, reentrancy and input validation regressions.

use deltaui::prelude::*;
use deltaui::reactive::{Owner, action, run_tasks, spawn_in};
use deltaui::testing::Harness;

#[test]
fn toast_action_after_show_removal() {
    let shown = signal(true);
    let mut h = Harness::with_size(400, 300, move || {
        show(
            move || shown.get(),
            move || {
                let mine = signal(0);
                button("delete").on_click(move || {
                    toast(Toast::new("Deleted").action("Undo", move || mine.set(1)));
                    shown.set(false);
                })
            },
        )
    });
    h.click_text("delete");
    h.pump_settled();
    assert!(h.find_text("delete").is_none());
    h.click_text("Undo");
}

#[test]
fn dismiss_after_close() {
    let saved = signal(None);
    let mut h = Harness::new(move || {
        button("show").on_click(move || saved.set(Some(deltaui::show_toast("Toast"))))
    });
    h.click_text("show");
    drop(h);
    saved.get().unwrap().dismiss();
}

#[test]
fn spawn_in_closed_owner() {
    let owner = Owner::new_root();
    let mine = owner.with(|| signal(1));
    owner.dispose();
    let task = spawn_in(owner, async move {
        mine.set(2);
    });
    assert!(task.is_finished());
    run_tasks();
}

#[test]
fn action_closes_owner() {
    let owner = Owner::new_root();
    let a = owner.with(|| action(|()| async {}).on_result(move |_| owner.dispose()));
    a.dispatch(());
    run_tasks();
}

#[test]
fn action_longer_than_callback() {
    let a = action(|()| async {});
    let called = signal(false);
    a.on_result(move |_| called.set(true));
    let page = Owner::new_root();
    page.with(|| {
        let local = signal(false);
        a.on_result(move |_| local.set(true));
    });
    page.dispose();
    a.dispatch(());
    run_tasks();
    assert!(called.get());
}

#[test]
fn cleanup_uses_local_signal() {
    let page = Owner::new_root();
    let saved = signal(0);
    let state = page.with(|| {
        let state = signal(0);
        deltaui::reactive::on_cleanup(move || {
            state.set(1);
            saved.set(state.get());
        });
        state
    });
    page.dispose();
    assert_eq!(saved.get(), 1);
    assert!(state.is_disposed());
}

#[test]
fn closing_on_resize() {
    let open = signal(true);
    let mut h = Harness::new(move || {
        window(
            open,
            WindowOptions::new("Tool").size(300., 200.),
            move || {
                let w = use_window();
                effect(move || {
                    if w.width() > 350. {
                        open.set(false)
                    }
                });
                text("Example")
            },
        )
    });
    h.pump_settled();
    h.switch_to_window("Tool");
    h.resize(400, 200);
    assert!(!open.get());
}

#[derive(Store, Clone)]
struct Item {
    value: u32,
}

#[test]
fn ownerless_store() {
    let list = StoreVec::<Item>::new(vec![]);
    let page = Owner::new_root();
    page.with(|| list.push(Item { value: 1 }));
    page.dispose();
    assert_eq!(list.snapshot()[0].value, 1);
}

#[test]
fn removed_store_index() {
    let list = StoreVec::<Item>::new(vec![]);
    assert!(list.try_remove(0).is_none());
    assert!(list.try_insert(1, Item { value: 42 }).is_none());
    list.try_insert(0, Item { value: 3 }).unwrap();
    list.move_item(0, 3);
    assert_eq!(list.try_remove(0).unwrap().value, 3);
}

#[test]
fn invalid_pixels() {
    for (w, h) in [(0, 1), (1, 0), (u32::MAX, u32::MAX)] {
        assert!(deltaui::ImageSource::try_from_rgba8(w, h, vec![]).is_err());
    }
    assert!(deltaui::ImageSource::try_from_rgba8(1, 1, vec![255; 3]).is_err());
    assert!(deltaui::ImageSource::try_from_rgba8(1, 1, vec![255; 4]).is_ok());
    let _ = deltaui::ImageSource::from_rgba8(1, 1, vec![255; 3]);
}

#[test]
fn invalid_range() {
    let mut h = Harness::with_size(300, 100, || {
        slider(signal(2.), std::ops::RangeInclusive::new(5., 1.))
    });
    h.pump_settled();
    h.click(h.find_role(deltaui::accesskit::Role::Slider)[0]);
}

#[test]
fn invalid_range_slider() {
    let mut h = Harness::with_size(300, 100, || {
        range_slider(
            signal(2.),
            signal(3.),
            std::ops::RangeInclusive::new(5., 1.),
        )
    });
    h.pump_settled();
    h.drag((25., 10.), (100., 10.), 5);
}

#[test]
fn nested_signal_update() {
    let s = signal(0);
    assert_eq!(s.try_with(|_| s.try_update(|x| *x = 1)), Some(None));
    assert_eq!(s.try_update(|_| s.try_with(|x| *x)), Some(None));
    assert_eq!(s.get(), 0);
}

#[test]
fn stale_memo() {
    let (m, owner) = deltaui::reactive::create_root(|| memo(|| true));
    owner.dispose();
    assert_eq!(m.try_with(|x| *x), None);
}

#[test]
fn stale_stored_value() {
    let (v, owner) = deltaui::reactive::create_root(|| deltaui::reactive::StoredValue::new(0));
    owner.dispose();
    assert_eq!(v.try_update_value(|n| *n += 1), None);
}

#[test]
fn resource_closes_owner() {
    let owner = Owner::new_root();
    owner.with(|| deltaui::reactive::resource(|| (), move |_| async move { owner.dispose() }));
    run_tasks();
}

#[test]
fn router_first_used_in_page() {
    let shown = signal(true);
    let mut h = Harness::new(move || {
        show(
            move || shown.get(),
            || {
                let path = deltaui::router::location();
                text(move || path.get().to_string())
            },
        )
    });
    shown.set(false);
    h.pump();
    deltaui::router::push("/elsewhere");
    assert_eq!(deltaui::router::location().get().path(), "/elsewhere");
}

#[test]
fn animated_slider_exit() {
    let shown = signal(true);
    let mut h = Harness::new(move || {
        column(show(
            move || shown.get(),
            || {
                let value = signal(0.5);
                slider(value, 0.0..=1.0).style(|s| {
                    s.background(Color::WHITE)
                        .exit(|s| s.background(Color::BLACK))
                })
            },
        ))
    });
    h.set_motion(true);
    h.render();
    shown.set(false);
    h.pump();
    h.render();
    h.animate(16);
    h.render();
}

#[test]
fn rect_in_canvas() {
    let mut h = Harness::new(|| {
        let r = deltaui::NodeRef::new();
        column((
            text("hello").node_ref(&r),
            canvas(move |_, size| {
                // The first pass collects dependencies on a scratch surface.
                let rect = r.rect();
                if size.width > 1.0 {
                    assert!(rect.is_none());
                }
            })
            .style(|s| s.size(100., 100.)),
        ))
    });
    h.render();
}

#[test]
fn stale_low_level_node() {
    let h = Harness::new(|| text("hello"));
    let id = h.find_text("hello").unwrap();
    drop(h);
    assert_eq!(
        deltaui::low_level::with_tree(|t| t.rect_of(id)),
        deltaui::kurbo::Rect::ZERO
    );
}

#[test]
fn stale_low_level_window() {
    let h = Harness::new(|| text("hello"));
    let win = h.window();
    drop(h);
    assert_eq!(
        deltaui::low_level::with_tree(|t| t.window_size(win)),
        (0., 0.)
    );
}

#[test]
fn missing_window() {
    assert!(try_use_window().is_none());
}

#[test]
fn missing_context() {
    assert_eq!(deltaui::reactive::use_context::<u64>(), None);
}

#[test]
fn missing_context_owner() {
    assert!(!deltaui::reactive::try_provide_context(42u64));
}

#[test]
fn negative_length() {
    assert!(deltaui::layout::Length::try_px(-2.0).is_none());
}

#[test]
fn duration_overflow() {
    let _sleep = deltaui::reactive::sleep(std::time::Duration::MAX);
}

#[test]
fn router_reentry() {
    deltaui::router::push("/other");
    effect(|| {
        let _ = deltaui::router::location().get();
    });
    deltaui::router::set_hash_mode(true);
}

#[test]
fn control_owner_cancels_task() {
    let ((), owner) = deltaui::reactive::create_root(|| {
        let local = signal(false);
        spawn_local(async move {
            local.set(true);
        });
    });
    owner.dispose();
    run_tasks();
}

#[test]
fn control_disposed_access() {
    let (local, owner) = deltaui::reactive::create_root(|| signal(false));
    owner.dispose();
    assert_eq!(local.try_update(|x| *x = true), None);
    assert_eq!(local.try_with(|x| *x), None);
}

#[test]
fn control_router_from_parent() {
    let _ = deltaui::router::location();
    router_first_used_in_page();
}

#[test]
fn pause_callback_can_query_app_state() {
    let paused = signal(false);
    let mut h = Harness::new(move || {
        deltaui::system::on_pause(move || {
            paused.set(deltaui::app_state().get() == deltaui::AppState::Background)
        });
        empty()
    });
    h.set_window_focus(true);
    h.set_window_focus(false);
    assert!(paused.get());
}

#[test]
fn cloning_context_can_access_the_graph() {
    struct State;
    impl Clone for State {
        fn clone(&self) -> Self {
            let _local = signal(0);
            State
        }
    }
    let owner = Owner::new_root();
    owner.with(|| {
        assert!(deltaui::reactive::try_provide_context(State));
        assert!(deltaui::reactive::use_context::<State>().is_some());
    });
    owner.dispose();
}

#[test]
fn nested_custom_exit_keeps_the_last_drawing() {
    let shown = signal(true);
    let mut h = Harness::with_size(100, 100, move || {
        column(show(
            move || shown.get(),
            || {
                let red = signal(Color::from_rgb8(210, 0, 0));
                container(
                    canvas(move |p, size| {
                        p.fill_rect(
                            deltaui::kurbo::Rect::from_origin_size((0., 0.), size),
                            red.get(),
                        );
                    })
                    .style(|s| s.size(40., 40.)),
                )
                .style(|s| {
                    s.exit(|s| s.color(Color::WHITE).opacity(0.0)).transition(
                        deltaui::Transition::new(
                            std::time::Duration::from_secs(2),
                            deltaui::reactive::Easing::Linear,
                        ),
                    )
                })
            },
        ))
        .style(|s| s.background(Color::BLACK))
    });
    h.set_motion(true);
    assert_eq!(h.render().get_pixel(10, 10).0[0], 210);
    shown.set(false);
    h.pump();
    h.animate(50);
    assert!(h.render().get_pixel(10, 10).0[0] > 100);
    h.animate(2500);
    assert_eq!(h.render().get_pixel(10, 10).0[0], 0);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn failed_worker_returns_an_error_and_the_ui_keeps_running() {
    let done = signal(false);
    let mut h = Harness::new(move || {
        spawn_local(async move {
            use deltaui::reactive::try_unblock;
            assert!(try_unblock(|| panic!("worker failed")).await.is_err());
            assert_eq!(try_unblock(|| 42).await.unwrap(), 42);
            done.set(true);
        });
        empty()
    });
    h.pump_until(std::time::Duration::from_secs(5), |_| done.get());
}

#[test]
fn disposed_list_rejects_late_push() {
    let (list, owner) = deltaui::reactive::create_root(|| StoreVec::<Item>::new(vec![]));
    owner.dispose();
    assert!(list.try_push(Item { value: 5 }).is_none());
}

#[test]
fn window_properties_are_safe_after_close() {
    let saved = signal(None);
    let h = Harness::new(move || {
        saved.set(Some(use_window()));
        empty()
    });
    let window = saved.get().unwrap();
    assert!(!window.is_closed());
    drop(h);
    assert!(window.is_closed());
    assert_eq!(window.size(), deltaui::kurbo::Size::ZERO);
    assert_eq!(window.scale_factor(), 1.);
    assert!(!window.is_focused());
    assert!(window.position().is_none());
    assert!(window.monitor().is_none());
}

#[test]
fn invalid_tree_edits_leave_the_original_children_intact() {
    deltaui::low_level::with_tree(|t| {
        let a = t.new_box(Default::default());
        let b = t.new_box(Default::default());
        let c = t.new_box(Default::default());
        t.add_child(a, b);
        t.add_child(a, c);
        t.add_child(b, a);
        t.add_child(b, c);
        t.splice_children(a, 1, usize::MAX, &[]);
        t.splice_children(a, 1, 1, &[b]);
        t.splice_children(a, 0, 2, &[b, b]);
        t.swap_children(a, 0, usize::MAX);
        assert!(t.parent(a).is_none());
        assert_eq!(t.children(a), &[b, c]);
        t.remove_subtree(a);
        t.add_child(a, b);
        assert!(t.children(a).is_empty());
        assert_eq!(t.parent(b), None);
    });
}

#[test]
fn unowned_action_outlives_the_dispatching_view() {
    let save = action(|n: i32| async move { n });
    let owner = Owner::new_root();
    owner.with(|| save.dispatch(42));
    owner.dispose();
    run_tasks();
    assert!(!save.pending());
    assert_eq!(save.value(), Some(42));
}

#[test]
fn removing_loading_children_updates_suspense_once() {
    use deltaui::reactive::{SuspenseContext, resource};
    let root = Owner::new_root();
    root.with(|| {
        let boundary = SuspenseContext::provide();
        let start = || {
            let child = Owner::new();
            child.with(|| resource(|| (), |_| std::future::pending::<()>()));
            child
        };
        let first = start();
        let second = start();
        assert_eq!(boundary.pending(), 2);
        first.dispose();
        assert_eq!(boundary.pending(), 1);
        second.dispose();
        assert_eq!(boundary.pending(), 0);
    });
    root.dispose();
}
