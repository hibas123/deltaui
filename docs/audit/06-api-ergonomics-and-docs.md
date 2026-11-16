# 06 API ergonomics and documentation

State: deltaui 0.0.38 (`0cd0cf2`). Paths are relative to `crates/deltaui/src`. Consumer paths are
relative to `/home/fabian/Dokumente/Projekte` (rca-gui: `/home/fabian/Dokumente/Arbeit/rca`).
Ease of use is the goal you ranked first, so severities here are judged against that.

## What works well (seen in the consumers)

- The mental model is small: functions that return `impl View`, `Copy` signals, closures for
  dynamic parts. All five consumers use `signal`, `memo`, `resource`/`action`, `persisted`,
  `t()`, `modal`, `toast`, `confirm(..).await` directly and none reimplemented them.
- `ui!` is adopted where screens are form-heavy (194 uses in BuddyBox, 45 in AIThingy, 29 in
  rca-gui) and the builder style elsewhere; both work for custom components without registration.
- The headless `Harness` is used by every consumer for UI tests; it is the library's strongest
  ergonomic asset.
- Layout defaults carry weight: after 0.0.35 the consumers each removed a commit's worth of
  `fill_width()` calls ("Drop fill_width calls that containers in a column make unnecessary").
- Public items are documented: only 188 public items lack a doc comment, 121 of them in the
  low-level `tree.rs` (`cargo rustc -- -W missing_docs`).

---

## API-01 Type erasure is needed constantly: 382 `.into_any()` calls in five apps

- **Category:** ergonomics
- **Severity:** high
- **Evidence (counted):** `.into_any()` appears 143 times in rca-gui (5.8k lines), 87 in AIThingy,
  84 in FGraph (5.8k lines), 53 in BuddyBox, 15 in the launcher: about one per 40 to 70 lines in
  the three desktop apps. Typical sites: every arm of an `if`/`match` inside `dynamic`
  (`control.rs:146-158` wants one `V`), helper functions that return different widgets
  (`rca-gui/src/dialogs/keys.rs:23,38,94,108,133`), lists of mixed children
  (`AIThingy/crates/ui/src/chat.rs:408,647` build `Vec<AnyView>`), and `empty().into_any()` for
  "nothing" (`AndroidLauncherCyberpunk/src/drawer.rs:73`). The library needs it too:
  `show` boxes both branches (`control.rs:227,242`).
- **Impact:** G7. Noise in every screen, and a compile error the first time someone writes two
  branches.
- **Proposed fix:** make the common shapes not need it: (1) `impl View for Either<A, B>` and let
  `ui!`'s `if`/`match` generate it (it already knows the arms); (2) `dynamic`, `show` and
  `for_each` accept closures returning `impl IntoView` where `AnyView: From<V>` and erase
  internally (they allocate per render anyway); (3) `impl View for Box<dyn …>` so a function can
  return `AnyView` through `?`-like sugar: `fn row() -> AnyView` with a blanket
  `impl<V: View> From<V> for AnyView`; (4) `Option<V>` already renders nothing: document it next
  to `show`.
- **Effort:** M
- **Breaking change:** no (additive); a later clean-up may deprecate explicit calls

## API-02 Constructors of similar widgets take their arguments in different shapes

- **Category:** inconsistency
- **Severity:** medium
- **Evidence (read; signatures from `widgets/*.rs`):**

  | Aspect | Variants found |
  |---|---|
  | Text arguments | `impl IntoText` (reactive): `text`, `button`, `checkbox`, `badge`, `chip`, `banner`, `field`, `tooltip`. `impl Into<String>` (static): `confirm`/`alert`/`prompt` titles, `avatar`, `span`, `link`. `&str` (static, copied): `markdown(source)`, `selectable_markdown` |
  | Return type | A builder view: `card → CardView`, `chip → ChipView`, `circular_progress → CircularProgressView`. A finished `Element` with no options: `container`, `center`, `badge`, `progress`, `divider`, `tag_input`, `pagination`, `time_input`, `icon`, `timeline` |
  | Reactive inputs | A closure: `progress(impl Fn() -> Option<f64>)`, `image(impl Fn() -> ImageSource)`, `table(impl Fn() -> Vec<T>)`. A signal: `slider(Signal<f64>)`, `pagination(page: Signal<usize>, page_count: impl Fn() -> usize)`. A plain value next to a reactive one: `segmented_progress(done: impl Fn() -> usize, total: usize)` |
  | Variants of one widget | Suffixed functions instead of options: `tag_input`/`tag_input_with`, `dropdown`/`dropdown_dynamic`, `icon`/`icon_sized`/`icon_dynamic`, `svg`/`svg_dynamic`, `sidebar`/`sidebar_routed`, `tree`/`tree_async`, `image`/`image_async`, `toast`/`show_toast` |
  | Choosing one of several | Four widgets: `select` (index, `widgets/number.rs:164`), `dropdown` (keyed), `dropdown_dynamic`, `combobox`, plus `radio_group`, `segmented`, `multi_select` |
  | Odd one out | `labelled(label, control) -> (Element, Element)` returns a tuple (`widgets/form.rs`) |

  Consequence seen in a consumer: a streaming chat cannot pass a reactive source to
  `markdown(&str)`, so AIThingy re-renders through `dynamic` and builds `Vec<AnyView>`
  (`AIThingy/crates/ui/src/chat.rs:647`, `rich.rs`).
- **Impact:** G7 (discoverability: one cannot predict a signature from a neighbour).
- **Proposed fix:** write the convention down and apply it in one breaking release: text is
  always `impl IntoText`; every widget returns a builder view (even if it has no options yet, so
  options can be added without breaking); values the widget only reads are
  `impl Fn() -> T` through one `IntoSignal`-style trait that also accepts a plain value and a
  `Signal<T>`; variants become builder methods (`icon(i).size(20)`, `tree(..).load_async(..)`);
  merge `select` into `dropdown`.
- **Effort:** L
- **Breaking change:** yes

## API-03 `.style(..)` removes the widget's own builder methods, except on six widgets

- **Category:** inconsistency, trap
- **Severity:** medium
- **Evidence (verified by compiling `scratch/compile-fail/style_then_builder.rs`):**
  `slider(v, 0.0..=1.0).style(|s| s.width(200.0)).step(0.1)` fails with "no method named `step`
  found for struct `Styled<V>` … method `step` is available on `SliderView`", while
  `text("a").style(..).bold()` compiles. `Styled<V>` forwards methods only where a hand-written
  `forward!` block exists (`view.rs:321-335`): `TextView`, `ButtonView`, `CheckboxView`,
  `TextInputView`, `TextAreaView`, `PasswordInputView` (`widgets/basic.rs:266,428`,
  `widgets/controls.rs:392`, `widgets/fields.rs:117,204,327`). The other 45 of the 51
  `…View` builder types have none. `ui!` hides the problem by reordering (`crates/macros/src/ui.rs:26-47`), with its own
  hand-kept list (INC-14).
- **Impact:** G7. Method order matters in the builder style and not in the macro style; the error
  does not say "call `.style` last".
- **Proposed fix:** make `style` a method of every builder view through one trait
  (`trait Stylable { fn style_slot(&mut self) -> &mut Option<StyleFn> }` with a blanket
  `fn style(mut self, f) -> Self`), so the type does not change; keep `Styled<V>` only for foreign
  views. That removes `forward!`, the `LATE` reordering for `style`, and `base_style` plumbing.
- **Effort:** M
- **Breaking change:** yes (return type of `.style()`; source-compatible for most code)

## API-04 Callbacks differ in kind, payload and availability

- **Category:** inconsistency
- **Severity:** medium
- **Evidence (read; `grep "pub fn on_"` over `widgets/`):**
  - `Fn` vs `FnMut` for the same event: `ButtonView::on_click(impl FnMut())`
    (`widgets/basic.rs:373`) vs `ChipView::on_click(impl Fn())` (`widgets/extras.rs:292`);
    `on_submit(impl FnMut(String))` on text fields (`widgets/fields.rs:67,253`) vs
    `impl Fn(String)` on `combobox` and `terminal`.
  - Payloads: `on_change(impl Fn(&str))` (`widgets/fields.rs:79,191`) vs
    `on_search(impl Fn(String))` (`:381`) vs `on_select(impl Fn(String))`.
  - Availability: text fields have `on_change`, the checkbox `on_toggle`, dropdowns `on_select`;
    `slider`, `switch`, `radio_group`, `number_input`, `date_picker`, `color_picker` have no
    change callback at all (only the signal).
  - Parity inside one family: `text_input` has `on_submit`, `on_cancel`, `autofocus`,
    `read_only`, `family`; `text_area` lacks `on_submit` and `autofocus`; `password_input` lacks
    `on_change`, `read_only`, `autofocus`, `font_size` (`widgets/fields.rs:53-260`).
- **Impact:** G7.
- **Proposed fix:** all callbacks `impl FnMut(..) + 'static`; one name for "the user changed the
  value": `on_change(T)` on every input; generate the shared text-field options with one macro so
  the three fields cannot drift.
- **Effort:** M
- **Breaking change:** yes (names and closure kinds; mostly source-compatible)

## API-05 Inputs can only be bound two-way to a `Signal<T>` of exactly their type

- **Category:** ergonomics
- **Severity:** medium
- **Evidence (read):** `text_input(Signal<String>)`, `checkbox(Signal<bool>, ..)`,
  `slider(Signal<f64>, ..)`, `number_input`, `date_picker(Signal<Option<Date>>)`,
  `tag_input(Signal<Vec<String>>)`. There is no controlled form (`value: impl Fn() -> T` plus
  `on_change`), so an input cannot show a derived value, reject or transform an edit, or edit a
  part of a larger value without an intermediate signal and an effect that copies back.
  Consequences in consumers: BuddyBox keeps money as `Signal<String>` and parses it in validators
  (`BuddyBox/crates/ui/src/kit/form.rs:20-29`, `kit/format.rs:30-49`); rca-gui mirrors a template
  struct into dozens of signals (`rca-gui/src/form.rs:1-100`); 19 `untrack(` and 34
  `get_untracked` in BuddyBox mostly guard such copy effects. INC-09 (caret reset) makes the
  copy-back pattern worse.
- **Impact:** G7, G1.
- **Proposed fix:** a `Binding<T>` type that every input takes: `From<Signal<T>>`, plus
  `Binding::new(get, set)` and `signal.map(get, set)` for lenses (a store field, a parsed
  number). Stores already give one signal per field; a binding generalises that.
- **Effort:** M
- **Breaking change:** no if inputs take `impl Into<Binding<T>>`

## API-06 A single child in `column`/`row` must be written as a one-tuple, and the error does not say so

- **Category:** ergonomics, error message
- **Severity:** medium
- **Evidence (verified):** `column(for_each(..))` fails with "the trait bound `For<…>: ViewSeq`
  is not satisfied … the following other types implement trait `ViewSeq`: (), (A, B), (A, B, C)…"
  (hit while writing `scratch/bench/src/bin/verify.rs`; it compiles as `column((for_each(..),))`).
  `ViewSeq` is implemented for tuples up to 16, `Vec<V>`, `()` and `Children`
  (`view.rs:427-494`), not for a single view; single-child widgets use a different trait,
  `IntoChild` (`:541-564`). More than 16 children need nesting or a `Vec` of `AnyView`.
- **Impact:** G7: among the first errors a new user meets.
- **Proposed fix:** `#[diagnostic::on_unimplemented(message = "`{Self}` is not a list of views",
  note = "wrap a single view in a tuple: `column((view,))`, or use `ui!`")]` on `ViewSeq` (stable
  since Rust 1.78). An `impl<V: View> ViewSeq for V` would conflict with the tuple impls only if
  tuples implemented `View`, which they do not; check whether coherence allows it and prefer that.
- **Effort:** S
- **Breaking change:** no

## API-07 The crate root exports the internal tree

- **Category:** API surface
- **Severity:** medium
- **Evidence (read; counted):** `lib.rs:107,126-128` re-export `input::*`, `text::*`, `theme::*`,
  `tree::*`. That makes `Tree` (with public fields `text_color`, `stack_gap`, `stats`, `mods`),
  `with_tree`, `Handlers`, `Ptr`, `Spec`, `Custom`, `LayerBehavior`, `add_layout_hook`, `settle`,
  `Fonts`, `with_fonts`, `shape`, `TextLeaf`, `PointerEvent`, `pointer`, `wheel`, `key`,
  `commit_text` part of the public API at the top level. Of the 188 undocumented public items,
  121 are in `tree.rs`, 13 in `input.rs`, 10 in `text.rs`. `Tree::node` indexes by slot only
  (`tree.rs:340-347`), so a stale id passed to a public setter can address another node.
  Consumers do reach in: the launcher calls `with_tree(|t| t.set_clip(..))` and `t.rect_of(..)`
  (`AndroidLauncherCyberpunk/src/drawer.rs:83,315`, `cutout.rs:306,336`) because there is no
  `.clip()` modifier and no public "where is this view" query.
- **Impact:** G7 (discoverability: `deltaui::` completes to plumbing), and every internal
  refactoring (PERF-02, PERF-03) becomes a breaking change.
- **Proposed fix:** move the plumbing to `deltaui::low_level` (or `deltaui::tree`), documented as
  the custom-widget API with weaker stability; add what consumers reached for (`ViewExt::clip()`,
  `ViewExt::on_layout(|rect| ..)` or a `NodeRef` with `rect()`); check generations in `node()`.
- **Effort:** M
- **Breaking change:** yes (paths)

## API-08 Documentation is a 1,057-line README plus API comments whose examples are never compiled

- **Category:** documentation
- **Severity:** medium
- **Evidence (counted):**
  - 202 of 205 doc examples are marked `ignore` (`scratch/logs/test.log`: "ignored 202, ok 3").
    README examples are kept alive by a hand-made copy in `tests/readme.rs`.
  - `cargo doc` reports 30 unresolved intra-doc links and 4 other warnings
    (`scratch/logs/doc.log`).
  - The guide is `README.md` (1,057 lines, 60 code blocks) plus `docs/theming.md`; there is no
    tutorial, no "how do I" pages (custom widget, async data, Android packaging, testing), no
    migration notes although the consumers lag by releases and the CHANGELOG is 428 lines for 38
    versions.
  - Two README screenshots are wrong: `docs/screenshots/inputs.png` shows the Counter page with a
    German sidebar, `docs/screenshots/light.png` still shows the old name "nativegui".
    `scripts/screenshots.sh` clicks English labels (`click:Inputs`) while the gallery follows the
    system locale, so on a German system the script silently captures the wrong page.
  - `docs/forks.md` describes Masonry crates that are no longer dependencies (INC-10).
- **Impact:** G7 for anyone who is not the author; examples that are not compiled drift with
  every breaking release, and API-02 to API-05 plan several.
- **Proposed fix:** compile the examples: a hidden prelude (`# use deltaui::prelude::*;`) and
  `no_run` instead of `ignore`; `#![warn(rustdoc::broken_intra_doc_links)]` in CI; split the
  README into an mdBook (concepts, widgets with screenshots generated by the harness, platform
  guides, testing, migration); pin the locale in `screenshots.sh` and make `run_script` fail on a
  missing label.
- **Effort:** L
- **Breaking change:** no

---

## Low-severity findings

| ID | Title | Category | Evidence | Impact | Proposed fix | Effort | Breaking |
|---|---|---|---|---|---|---|---|
| API-09 | `disabled` means two things and only takes a closure | naming | `ViewExt::disabled(impl Fn() -> bool)` disables a view (`view.rs:233`); `Style::disabled(impl FnOnce(Style) -> Style)` styles the disabled state (`style.rs:439`). A constant needs `.disabled(|| true)` | G7 | `disabled(impl IntoSignal<bool>)`; rename the style variant `when_disabled` (and `when_hovered`, …) | S | yes |
| API-10 | Failures are reported as `bool`, `Option` or an opaque string | error handling | `notify(..) -> bool` (`notifications.rs:72`), `open_url -> bool` on Android (`android.rs:489`), `clipboard::read_text() -> Option<String>`, `App::run -> Result<(), Error>` where `Error(String)` (`app.rs:132-147`) | G7 | A small `enum Error { Unsupported, PermissionDenied, Platform(String), … }` used by the platform services | M | yes |
| API-11 | Renderer and frame behaviour can only be set through environment variables | configuration | `DELTAUI_RENDERER`, `DELTAUI_NOVSYNC`, `DELTAUI_ATLAS_SIZE`, `DELTAUI_MEMORY_HINTS`, `DELTAUI_CACHE_DIR`, `DELTAUI_WINDOW_SIZE` (`gpu.rs:118,160-186,477-482`, `desktop.rs:131`) | G7, G3 (an app cannot offer "use software rendering") | `App::renderer(Renderer::Auto|Gpu|Cpu)`, `App::vsync(bool)`; keep the variables as overrides | S | no |
| API-12 | Fonts and families must be `'static` | API limit | See MIS-04 | G7 | See MIS-04 | S | yes |
| API-13 | Two authoring styles double the documentation surface | consistency | README shows the Quick start with builders and the examples with `ui!` ("They are written with the `ui!` macro; the Quick start above shows the same thing with plain builder functions"); each widget's docs show one or both (`widgets/number.rs:164-190`) | G7 | Decide which is primary in the docs (your decision, see roadmap D-3) and show the other in a collapsed block | S | no |
