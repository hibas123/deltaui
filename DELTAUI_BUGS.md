# Panics seen in deltaui (with what we know and what we don't)

Two panics came up while building the list view. Both are worked around in FGraph. The first
looks like a deltaui bug; the second is a re-entrancy trap that may deserve a clearer error.
Neither has a minimal deltaui-only reproduction yet — see "Not established".

## 1. `remove_child: child not found`

```
thread 'main' panicked at deltaui_masonry_core-0.4.3/src/core/contexts.rs:1689:18:
remove_child: child not found
```

Seen on deltaui **0.0.12** (masonry_core 0.4.3), in a real window and in the headless harness.
The app dies; nothing is recoverable.

**Backtrace (relevant frames):**

```
MutateCtx::remove_child                              contexts.rs:1689
deltaui::control::replace_single::{closure}          control.rs:169   <- a `dynamic` view swapping its child
deltaui::bridge::queue_edit::{closure}               bridge.rs:297
masonry_core::passes::mutate::mutate_widget
RenderRoot::edit_widget_deferred
deltaui::bridge::apply_ops                           bridge.rs:325
Harness::pump  (in the app: the frame's edit pass)
```

So a **queued edit of a `dynamic` view** removes its old child, and the old child is no longer
there. The `Passthrough` wrapper (the `Host::Wrapper` branch of `replace_single`) holds a child
that was already removed or replaced.

### When it happened

In the list view (`src/listview.rs`), selecting a search hit did two things at once:

1. put the hit's node into the shared `Graph::nodes` map (so the viewer could show it), and
2. set `Graph::selected` to it.

The node was **not connected to anything** (an orphan: its parent had never been loaded). The
tree view (`src/treeview.rs`, alive but hidden in a `switcher`) builds its rows from
`Graph::nodes`; an orphan has no parent edge, so it appeared as an extra *root* and the tree's
rows and selection changed in the same frame.

The same happened in `Graph::reveal` (reveal a node: merge it first, then expand its ancestors,
then select it).

Observations that pin it down:

- Selecting without adding the node, or adding the node without selecting it: **no panic**.
- Adding and selecting together: **panic** after a few interactions (sorting the table, picking a
  filter, then selecting another row — or several reveals in a row).
- With the viewer pane removed from the list layout the panic remained, so it isn't the viewer's
  `dynamic`; with the tree's row list unchanged (no orphan) it stops.
- Not reproducible with a single selection from a fresh start; it needed earlier interactions.

### What we did

- Nodes known only from a search hit go into a separate map, `Graph::side`, that the tree and the
  canvas never read (`Graph::node(id)` looks in both). `src/graph.rs`, `src/listview.rs`.
- `Graph::reveal` no longer merges the node up front; it arrives with its parent's children.
- `reveal` waits 60 ms before selecting, so the tree has built the rows the expansions created
  (`src/graph.rs`). Without that delay one reveal-after-reveal sequence still panicked.

Regression tests (they fail loudly if the panic returns): `list_view_poke`,
`list_view_sort_then_select` (set `POKE="In,In,@300,List,@400"`), `list_view_reveal_twice`
in `tests/screens.rs`.

### Not established

- **Which widget.** The backtrace names only the `dynamic` host, not which view. The tree widget
  (rows rebuilt while selection moves) is our best guess, because the panic disappears when its
  rows stop changing; it is not proven.
- **Why the order matters.** Plausibly two edits to the same wrapper are queued in one frame (a
  node added, then the selection), and the second one removes a child the first one replaced — but
  we did not confirm this in deltaui's source.
- **Whether 0.0.13 still does it.** We found and worked around the panic on 0.0.12 and did not
  re-run the old code on 0.0.13.
- **A minimal repro** outside FGraph. The shortest one we have is app-level: in the list view
  with the 0.0.12 code, `In,In,README.TXT,meta,docs.zip` (sort twice, select, filter, select).

### Suggested

- `replace_single`/`Passthrough::set_child` should tolerate (or at least name) a child that is
  already gone, instead of panicking in masonry.
- A `tree` whose roots change while an item is selected should not be able to trigger it; a
  stress test that alternates root-set changes with selection changes would show whether it does.

## 2. `RefCell already borrowed` in the reactive runtime

```
thread 'main' panicked at deltaui_reactive-0.0.13/src/runtime.rs:269:57:
RefCell already borrowed
```

Seen on 0.0.13 right after moving the graph layout to `NodeGraph::arrange_with`.

**Cause (ours, confirmed):** an `effect` read the editor's graph (`node_count`, `node_size`) and, in
the same run, called `arrange_with`, which writes that graph. The write marks the running effect
dirty and the runtime re-ran it *inside itself*; `computation.borrow_mut().run()` was already
borrowed.

**Fix:** compute a signature of the layout's inputs in the effect and call `arrange_with` from
`spawn_local`, so it runs after the effect finished (`Graph::relayout`, `src/graph.rs`).

**For deltaui:** writing a signal that the running effect itself reads is easy to do by accident
(this one worked before with `set_position`, because the writes were skipped when nothing
changed). It would help if the runtime queued the re-run or reported "effect writes its own
dependency" instead of a bare `RefCell` panic.
