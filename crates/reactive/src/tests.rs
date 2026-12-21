use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use std::task::{Poll, Waker};

use crate::*;

fn counter() -> (Rc<Cell<u32>>, impl Fn() + Clone) {
    let count = Rc::new(Cell::new(0));
    let c = count.clone();
    (count, move || c.set(c.get() + 1))
}

#[test]
fn effect_reruns_on_signal_change() {
    let (runs, inc) = counter();
    let ((), owner) = create_root(|| {
        let a = signal(1);
        let seen = Rc::new(Cell::new(0));
        let s = seen.clone();
        effect(move || {
            s.set(a.get());
            inc();
        });
        assert_eq!(seen.get(), 1);
        a.set(5);
        assert_eq!(seen.get(), 5);
    });
    assert_eq!(runs.get(), 2);
    owner.dispose();
}

#[test]
fn memo_only_propagates_real_changes() {
    let (runs, inc) = counter();
    create_root(|| {
        let n = signal(0);
        let even = memo(move || n.get() % 2 == 0);
        effect(move || {
            even.get();
            inc();
        });
        n.set(2);
        n.set(4);
        assert_eq!(runs.get(), 1);
        n.set(5);
        assert_eq!(runs.get(), 2);
    });
}

#[test]
fn diamond_runs_effect_once_and_glitch_free() {
    create_root(|| {
        let a = signal(1);
        let b = memo(move || a.get() * 2);
        let c = memo(move || a.get() * 3);
        let log = Rc::new(RefCell::new(Vec::new()));
        let l = log.clone();
        effect(move || l.borrow_mut().push((b.get(), c.get())));
        a.set(2);
        assert_eq!(*log.borrow(), vec![(2, 3), (4, 6)]);
    });
}

#[test]
fn batch_defers_effects() {
    let (runs, inc) = counter();
    create_root(|| {
        let a = signal(0);
        let b = signal(0);
        effect(move || {
            a.get();
            b.get();
            inc();
        });
        batch(|| {
            a.set(1);
            b.set(1);
        });
    });
    assert_eq!(runs.get(), 2);
}

#[test]
fn dynamic_dependencies() {
    let (runs, inc) = counter();
    create_root(|| {
        let cond = signal(true);
        let a = signal(0);
        let b = signal(0);
        effect(move || {
            if cond.get() {
                a.get()
            } else {
                b.get()
            };
            inc();
        });
        cond.set(false); // 2
        a.set(1); // no longer a dependency
        assert_eq!(runs.get(), 2);
        b.set(1); // 3
        assert_eq!(runs.get(), 3);
    });
}

#[test]
fn nested_effects_and_cleanups_are_disposed_on_rerun() {
    let (inner_runs, inc) = counter();
    let (cleanups, inc_cleanup) = counter();
    create_root(|| {
        let outer = signal(0);
        let inner = signal(0);
        effect(move || {
            outer.get();
            let inc = inc.clone();
            effect(move || {
                inner.get();
                inc();
            });
            on_cleanup(inc_cleanup.clone());
        });
        assert_eq!(inner_runs.get(), 1);
        outer.set(1); // old inner effect disposed, new one created
        assert_eq!((inner_runs.get(), cleanups.get()), (2, 1));
        inner.set(1); // only one inner effect alive
        assert_eq!(inner_runs.get(), 3);
    });
}

#[test]
fn dispose_frees_all_nodes_and_runs_cleanups() {
    let (cleanups, inc) = counter();
    let before = runtime::with_runtime(|rt| rt.node_count());
    let ((), owner) = create_root(|| {
        let a = signal(1);
        let m = memo(move || a.get() + 1);
        effect(move || {
            m.get();
        });
        on_cleanup(inc);
    });
    owner.dispose();
    assert_eq!(cleanups.get(), 1);
    assert_eq!(runtime::with_runtime(|rt| rt.node_count()), before);
}

#[test]
fn context_is_inherited() {
    create_root(|| {
        provide_context(42u32);
        let child = Owner::new();
        child.with(|| {
            assert_eq!(use_context::<u32>(), Some(42));
            assert_eq!(use_context::<i64>(), None);
        });
    });
}

#[test]
fn effect_writing_other_signal() {
    create_root(|| {
        let a = signal(1);
        let doubled = signal(0);
        effect(move || doubled.set(a.get() * 2));
        a.set(3);
        assert_eq!(doubled.get_untracked(), 6);
    });
}

#[test]
fn effect_writing_its_own_dependency_reruns_after_it_returns() {
    create_root(|| {
        let n = signal(0);
        let runs = Rc::new(Cell::new(0));
        let r = runs.clone();
        effect(move || {
            r.set(r.get() + 1);
            if n.get() < 3 {
                n.set(n.get() + 1);
            }
        });
        assert_eq!(n.get_untracked(), 3);
        assert_eq!(runs.get(), 4);
    });
}

// --- MARK: Async

/// A future that completes when `complete` is called.
#[derive(Clone, Default)]
struct Oneshot<T>(Rc<RefCell<(Option<T>, Option<Waker>)>>);

impl<T> Oneshot<T> {
    fn complete(&self, value: T) {
        let waker = {
            let mut state = self.0.borrow_mut();
            state.0 = Some(value);
            state.1.take()
        };
        if let Some(w) = waker {
            w.wake()
        }
    }

    fn wait(&self) -> impl Future<Output = T> + use<T>
    where
        T: 'static,
    {
        let state = self.0.clone();
        std::future::poll_fn(move |cx| {
            let mut state = state.borrow_mut();
            match state.0.take() {
                Some(v) => Poll::Ready(v),
                None => {
                    state.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
    }
}

#[test]
fn spawned_task_updates_signal() {
    create_root(|| {
        let value = signal(0);
        let shot = Oneshot::<i32>::default();
        let wait = shot.wait();
        spawn_local(async move { value.set(wait.await) });
        run_tasks();
        assert_eq!(value.get_untracked(), 0);
        shot.complete(7);
        run_tasks();
        assert_eq!(value.get_untracked(), 7);
    });
}

#[test]
fn task_is_aborted_when_owner_is_disposed() {
    let shot = Oneshot::<()>::default();
    let finished = Rc::new(Cell::new(false));
    let f = finished.clone();
    let wait = shot.wait();
    let (handle, owner) = create_root(|| {
        spawn_local(async move {
            wait.await;
            f.set(true);
        })
    });
    run_tasks();
    owner.dispose();
    assert!(handle.is_finished());
    shot.complete(());
    run_tasks();
    assert!(!finished.get());
}

#[test]
fn detached_and_spawned_in_tasks_outlive_the_owner_that_started_them() {
    let (outer, root) = create_root(Owner::current);
    let outer = outer.unwrap();
    let done = Rc::new(Cell::new(0));
    let (a, b, c) = (done.clone(), done.clone(), done.clone());
    let (wa, wb, wc) = (
        Oneshot::<()>::default(),
        Oneshot::<()>::default(),
        Oneshot::<()>::default(),
    );
    let (qa, qb, qc) = (wa.wait(), wb.wait(), wc.wait());
    // A dialog: its own owner, started from inside the app's.
    let dialog = outer.with(Owner::new);
    dialog.with(|| {
        spawn_local(async move {
            qa.await;
            a.set(a.get() + 1);
        });
        spawn_detached(async move {
            qb.await;
            b.set(b.get() + 10);
        });
        spawn_in(outer, async move {
            qc.await;
            c.set(c.get() + 100);
        });
    });
    run_tasks();
    dialog.dispose();
    for shot in [&wa, &wb, &wc] {
        shot.complete(());
    }
    run_tasks();
    // Only the task owned by the dialog was cancelled with it.
    assert_eq!(done.get(), 110);
    root.dispose();
}

#[test]
fn resource_refetches_and_cancels_stale_requests() {
    create_root(|| {
        let id = signal(1);
        let shots: Rc<RefCell<Vec<Oneshot<String>>>> = Rc::default();
        let s = shots.clone();
        let res = resource(
            move || id.get(),
            move |id| {
                let shot = Oneshot::default();
                s.borrow_mut().push(shot.clone());
                let wait = shot.wait();
                async move { format!("{id}: {}", wait.await) }
            },
        );
        run_tasks();
        assert!(res.loading());
        id.set(2); // cancels fetch #1
        run_tasks();
        shots.borrow()[0].complete("stale".into());
        run_tasks();
        assert_eq!(res.get(), None);
        shots.borrow()[1].complete("fresh".into());
        run_tasks();
        assert_eq!(res.get().as_deref(), Some("2: fresh"));
        assert!(!res.loading());
    });
}

#[test]
fn action_tracks_pending_and_value() {
    create_root(|| {
        let shot = Oneshot::<u32>::default();
        let s = shot.clone();
        let double = action(move |x: u32| {
            let wait = s.wait();
            async move { x * 2 + wait.await }
        });
        double.dispatch(10);
        run_tasks();
        assert!(double.pending());
        shot.complete(1);
        run_tasks();
        assert!(!double.pending());
        assert_eq!(double.value(), Some(21));
    });
}

#[test]
fn remote_setter_from_thread() {
    create_root(|| {
        let value = signal(0);
        let setter = value.remote_setter();
        std::thread::spawn(move || setter.set(99)).join().unwrap();
        run_tasks();
        assert_eq!(value.get_untracked(), 99);
    });
}

#[test]
fn interval_skips_missed_ticks_instead_of_catching_up() {
    use std::time::Duration;
    create_root(|| {
        let ticks = signal(0);
        interval(Duration::from_millis(5), move || ticks.update(|t| *t += 1));
        run_tasks();
        // A slow frame: the event loop is busy for ten periods.
        std::thread::sleep(Duration::from_millis(50));
        run_tasks();
        // Catching up would run the missed ticks back to back in this one pass, and a tick
        // slower than the period would never let a frame through again.
        assert_eq!(ticks.get_untracked(), 1, "one tick after the stall");
    });
}

#[test]
fn sleep_and_interval_fire() {
    use std::time::Duration;
    create_root(|| {
        let ticks = signal(0);
        let done = signal(false);
        interval(Duration::from_millis(5), move || ticks.update(|t| *t += 1));
        spawn_local(async move {
            sleep(Duration::from_millis(30)).await;
            done.set(true);
        });
        let start = std::time::Instant::now();
        while !done.get_untracked() {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(2));
            run_tasks();
        }
        assert!(
            ticks.get_untracked() >= 3,
            "ticks = {}",
            ticks.get_untracked()
        );
    });
}

#[test]
fn tween_reaches_target() {
    use std::time::Duration;
    create_root(|| {
        let open = signal(false);
        let width = tween(Duration::from_millis(40), Easing::EaseOut, move || {
            if open.get() { 100.0 } else { 0.0 }
        });
        assert_eq!(width.get_untracked(), 0.0);
        open.set(true);
        let mut seen_between = false;
        let start = std::time::Instant::now();
        while width.get_untracked() < 100.0 {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(3));
            run_tasks();
            let w = width.get_untracked();
            seen_between |= w > 0.0 && w < 100.0;
        }
        assert!(seen_between);
    });
}

#[test]
fn suspense_counts_loading_resources() {
    create_root(|| {
        let suspense = SuspenseContext::provide();
        let shot = Oneshot::<u32>::default();
        let s = shot.clone();
        let _res = resource(|| (), move |_| s.wait());
        run_tasks();
        assert_eq!(suspense.pending(), 1);
        shot.complete(1);
        run_tasks();
        assert_eq!(suspense.pending(), 0);
    });
}

#[test]
fn ui_channel_carries_values_from_threads_to_a_task() {
    create_root(|| {
        let log = signal(Vec::<i32>::new());
        let ended = signal(false);
        let (tx, mut rx) = ui_channel::<i32>();
        spawn_local(async move {
            while let Some(v) = rx.recv().await {
                log.update(|l| l.push(v));
            }
            ended.set(true);
        });
        run_tasks();
        assert!(log.get_untracked().is_empty());
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            tx2.send(1).unwrap();
            tx2.send(2).unwrap();
        })
        .join()
        .unwrap();
        tx.send(3).unwrap();
        run_tasks();
        assert_eq!(log.get_untracked(), vec![1, 2, 3]);
        assert!(!ended.get_untracked());
        drop(tx);
        run_tasks();
        assert!(
            ended.get_untracked(),
            "the task ends when all senders are gone"
        );
    });
}

#[test]
fn ui_channel_send_fails_after_the_receiver_is_gone() {
    let (tx, rx) = ui_channel::<i32>();
    drop(rx);
    assert_eq!(tx.send(5), Err(5));
}

#[test]
fn an_effect_that_writes_what_it_reads_settles() {
    let a = Signal::new(0);
    let b = Signal::new(0);
    let runs = std::rc::Rc::new(std::cell::Cell::new(0));
    let r = runs.clone();
    effect(move || {
        r.set(r.get() + 1);
        b.set(a.get() + 1);
        let _ = b.get();
    });
    assert_eq!(b.get(), 1);
    a.set(5);
    assert_eq!(b.get(), 6);
    assert!(runs.get() < 10);
}

/// INC-17: using a disposed signal says which signal it was.
#[test]
fn a_disposed_signal_names_where_it_was_created() {
    let (s, owner) = create_root(|| signal(1));
    owner.dispose();
    assert_eq!(s.try_with(|v| *v), None);
    let caught = std::panic::catch_unwind(|| s.get()).expect_err("get panics");
    let message = caught
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| caught.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap();
    assert!(message.contains("disposed"), "{message}");
    #[cfg(debug_assertions)]
    assert!(
        message.contains("tests.rs"),
        "names the creation site: {message}"
    );
}

#[test]
fn tasks_spawned_by_a_handler_end_with_its_component() {
    let ((), root) = create_root(|| {});
    let dialog = root.with(Owner::new);
    let (resumed, saved) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let (answer, save) = (Oneshot::<()>::default(), Oneshot::<()>::default());
    let (wait_answer, wait_save) = (answer.wait(), save.wait());
    let (r, s) = (resumed.clone(), saved.clone());
    // A click in a dialog: one task waits for an answer and then writes the dialog's state, one
    // saves whatever happens to the dialog (detached).
    let (seen, _) = run_handler(dialog, || {
        spawn_local(async move {
            wait_answer.await;
            r.set(true);
        });
        spawn_detached(async move {
            wait_save.await;
            s.set(true);
        });
        (use_context::<u8>(), ())
    });
    assert_eq!(seen, None);
    run_tasks();
    dialog.dispose(); // the dialog closed meanwhile
    answer.complete(());
    save.complete(());
    run_tasks();
    assert!(!resumed.get(), "the handler's task went with its component");
    assert!(saved.get(), "the detached one ran to its end");
    // Outside a handler, a task belongs to its component as before.
    let comp = root.with(Owner::new);
    let shot = Oneshot::<()>::default();
    let wait = shot.wait();
    let flag = Rc::new(Cell::new(false));
    let f = flag.clone();
    comp.with(|| {
        spawn_local(async move {
            wait.await;
            f.set(true);
        })
    });
    run_tasks();
    comp.dispose();
    shot.complete(());
    run_tasks();
    assert!(!flag.get());
}

#[cfg(feature = "devtools")]
mod devtools {
    use crate::inspect::{GraphNode, NodeKind, snapshot};
    use crate::*;

    fn find<'a>(graph: &'a [GraphNode], name: &str) -> &'a GraphNode {
        graph
            .iter()
            .find(|n| n.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("no node named {name}"))
    }

    #[test]
    fn the_snapshot_shows_the_graph_with_origins_runs_and_values() {
        let ((), owner) = create_root(|| {
            let count = signal(2).named("count");
            let line = line!() + 1;
            let doubled = memo(move || count.get() * 2).named("doubled");
            let log = signal(String::new());
            effect(move || log.set(format!("{}", doubled.get())));
            count.set(5);

            let graph = snapshot();
            let c = find(&graph, "count");
            let d = find(&graph, "doubled");
            assert_eq!((c.kind, d.kind), (NodeKind::Signal, NodeKind::Memo));
            assert_eq!(c.value.as_deref(), Some("5"));
            assert_eq!(d.value.as_deref(), Some("10"));
            assert_eq!(d.sources, [c.id]);
            assert_eq!(c.subscribers, [d.id]);
            assert_eq!(d.runs, 2);
            let at = d.origin.expect("memos know where they were made");
            assert!(at.file().ends_with("tests.rs") && at.line() == line);

            // The effect reads the memo and ran twice; the unnamed signal shows no value.
            let e = graph
                .iter()
                .find(|n| n.kind == NodeKind::Effect && n.sources == [d.id])
                .unwrap();
            assert_eq!(e.runs, 2);
            let unnamed = graph
                .iter()
                .find(|n| n.kind == NodeKind::Signal && n.name.is_none() && n.parent == c.parent)
                .unwrap();
            assert!(unnamed.value.is_none());
            // Parents come before their children.
            let parent = graph.iter().position(|n| Some(n.id) == c.parent).unwrap();
            let child = graph.iter().position(|n| n.id == c.id).unwrap();
            assert!(parent < child);
        });
        owner.dispose();
        assert!(
            snapshot()
                .iter()
                .all(|n| n.name.as_deref() != Some("count"))
        );
    }

    #[test]
    fn hidden_owners_are_left_out() {
        let ((), root) = create_root(|| {
            let shared = signal(1).named("shared");
            let tools = Owner::new();
            tools.with(|| {
                let _own = signal(0).named("tools-own");
                effect(move || {
                    shared.get();
                });
            });
            inspect::hide(&tools);
            let graph = snapshot();
            assert!(graph.iter().all(|n| n.name.as_deref() != Some("tools-own")));
            let s = find(&graph, "shared");
            assert!(s.subscribers.is_empty(), "the hidden effect isn't listed");
        });
        root.dispose();
    }
}

#[test]
fn timers_started_by_a_handler_end_with_its_owner() {
    use std::time::Duration;
    create_root(|| {
        let fired = std::rc::Rc::new(std::cell::Cell::new(0));
        let component = Owner::new();
        // A click handler of the component starts a timeout and an interval, then the component
        // goes away (the page is left) before they are due.
        let f = fired.clone();
        run_handler(component, move || {
            let (a, b) = (f.clone(), f.clone());
            timeout(Duration::from_millis(5), move || a.set(a.get() + 1));
            interval(Duration::from_millis(5), move || b.set(b.get() + 1));
        });
        run_tasks();
        component.dispose();
        std::thread::sleep(Duration::from_millis(20));
        run_tasks();
        assert_eq!(
            fired.get(),
            0,
            "a timer outlived the component that started it"
        );
    });
}

#[test]
fn binding_does_not_call_on_set_if_writing_closed_its_view() {
    let owner = Owner::new_root();
    let source = signal(false);
    let binding = owner.with(|| {
        let local = signal(false);
        effect(move || {
            if source.get() {
                owner.dispose();
            }
        });
        Binding::from(source).on_set(move |v| local.set(v))
    });
    binding.set(true);
    assert!(source.get());
    assert!(owner.is_disposed());
    assert_eq!(binding.try_set(false), None);
    assert_eq!(binding.try_with(|v| *v), None);
}

#[test]
fn binding_update_can_close_its_own_view() {
    let owner = Owner::new_root();
    let binding = owner.with(|| {
        let field = signal(0);
        Binding::new(move || field.get(), move |v| field.set(v))
    });
    binding.update(|v| {
        *v = 1;
        owner.dispose();
    });
}
