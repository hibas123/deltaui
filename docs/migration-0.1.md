# Migrating to 0.1

0.1.0 makes the API predictable in one breaking release (phase 2 of the audit roadmap). This
page lists every change an app may need, in the order of the roadmap, each with what to search
for and what to write instead.

## Modifiers keep the widget's type (API-03)

`.style(..)`, `.flex(..)`, `.flex_equal(..)`, `.keep_focus()`, `.disabled(..)`,
`.align_self(..)`, `.accessible_name(..)`, `.tooltip(..)`, `.tooltip_view(..)` and
`.context_menu(..)` no longer wrap the library's widgets in another type.

- Return types: `Styled<TextView>` becomes `TextView`; `Flexed<ButtonView>` becomes
  `ButtonView`, and so on. `Styled<V>` is still accepted (a deprecated alias of `Modified<V>`),
  but only views that don't have the modifiers themselves (a component returning `impl View`,
  `show`, `for_each`) produce it.
- Calls that failed to compile because a modifier came first now work:
  `slider(v, 0.0..=1.0).style(..).step(0.1)`. Nothing to change.
- Custom views implemented `View::base_style` / `View::build_unstyled`: these are gone. Apply
  the look in `build` (`element.style(..)` works on an `Element`).
