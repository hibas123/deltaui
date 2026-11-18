# Inputs and bindings

Every input edits a value through a `Binding<T>`: a `Signal<T>`, a part of a larger value (a
lens), or a getter and a setter. There is no second signal to keep in step and no effect that
copies back.

```rust,no_run
# use deltaui::prelude::*;
# #[derive(Clone)]
# struct Person { name: String, age: u32 }
# fn main() {
let name = signal(String::new());
let person = signal(Person { name: "Ada".into(), age: 36 });
let amount = signal(0.0_f64);

let a = text_input(name).placeholder("Your name");
// A field of a struct:
let b = text_input(person.lens(|p| p.name.clone(), |p, name| p.name = name));
// A number edited as text:
let c = text_input(Binding::new(
    move || amount.get().to_string(),
    move |t: String| {
        if let Ok(n) = t.parse() {
            amount.set(n)
        }
    },
));
# }
```

Every input has `on_change`, called after the user changed the value (not for changes made from
code). Callbacks are `FnMut`, so they can keep state of their own.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let wifi = signal(true);
let volume = signal(0.5);
let mut changes = 0;
let s = switch(wifi).on_change(|on| println!("Wi-Fi {on}"));
let v = slider(volume, 0.0..=1.0).on_change(move |v| {
    changes += 1;
    println!("volume {v} ({changes} changes)");
});
# }
```

## Text fields

`text_input`, `text_area`, `password_input` and `search_field` share their options:
`placeholder`, `on_submit`, `on_cancel`, `on_change`, `mono`, `family`, `font_size`, `read_only`
and `autofocus`. In a text area, Ctrl+Enter (Cmd+Enter) submits. With `.submit_on_enter()`
Enter submits too and Shift+Enter starts a new line, as in a chat's message field; while the
input method composes a word Enter goes to it, and Android's on-screen keyboard keeps its Enter
for new lines (a send button submits there). In a browser an on-screen keyboard's Enter can't be
told apart from a hardware one's, so it submits as well.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let message = signal(String::new());
let send = move |text: String| println!("send {text}");
let field = ui! {
    text_area(message, placeholder: "Message", on_submit: send, style: { height: 120.0 })
};
# }
```

<details>
<summary>Without the macro</summary>

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let message = signal(String::new());
let send = move |text: String| println!("send {text}");
let field = text_area(message)
    .placeholder("Message")
    .on_submit(send)
    .style(|s| s.height(120.0));
# }
```

</details>

Fields keep an undo history: Ctrl+Z undoes, Ctrl+Shift+Z or Ctrl+Y redoes (Cmd on macOS).
Typing is undone a word at a time, and a run of Backspaces at once. Setting the value from code
starts the history over (after sending a message, Ctrl+Z doesn't bring it back), and password
fields keep none. Long texts are cheap to edit: a text area lays out and draws by paragraph, so a
key costs the same in a 5,000-line log as in a short note.

A right-click (or the Menu key) opens the field's menu: undo, redo, cut, copy, paste, select all.
Text areas move by page with PageUp/PageDown and by paragraph with Ctrl+Up/Down; macOS uses its
own keys (Option for words, Cmd for the edges of lines and the text). On Linux, selecting text
sets the primary selection and the middle button pastes it.

Tell the on-screen keyboard what a field takes, and password managers what it holds:

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let (user, mail, pass) = (signal(String::new()), signal(String::new()), signal(String::new()));
let login = column((
    text_input(user).autofill(Autofill::Username),
    text_input(mail).kind(InputKind::Email).autofill(Autofill::Email),
    password_input(pass), // `Autofill::CurrentPassword` unless told otherwise
));
# }
```

`kind` picks the keyboard: digits for `InputKind::Number` and `Decimal` (`number_input` and
`time_input` ask for them), `@` for `Email`, a dial pad for `Phone`, a "search" key for `Search`
(`search_field`). `capitalize(..)` says which letters the keyboard capitalizes (text areas
capitalize sentences, single-line fields nothing) and `autocorrect(false)` turns off corrections
(they are off for e-mail addresses, links, numbers and passwords). `autofill(..)` matters on the
web: the browser's password manager and address autofill fill those fields.

## Choices

```rust,no_run
# use deltaui::prelude::*;
#[derive(Clone, PartialEq)]
enum Plan { Free, Pro }

# fn main() {
let plan = signal(Plan::Free);
let size = signal("m");
let city = signal(String::new());
let cities = ["Berlin", "Bern", "Bonn"];

let p = dropdown(plan, [(Plan::Free, "Free"), (Plan::Pro, "Pro")]);
let s = segmented(size, [("s", "Small"), ("m", "Medium"), ("l", "Large")]);
let c = combobox(city, move |typed| {
    cities.iter().filter(|c| c.starts_with(typed)).map(|c| c.to_string()).collect()
})
.placeholder("City");
# }
```

A dropdown's options can also come from a closure, so they follow signals:
`dropdown(choice, move || options.get())`.

## Forms

`field` puts a label, help text and an error around an input. A `Form` collects the checks:
errors show once a field was left, or for every field after `submit()`, which also focuses the
first invalid one.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let email = signal(String::new());
let form = Form::new();
let sign_up = column((
    field("Email", text_input(email))
        .required()
        .help("We'll never share it.")
        .validate(&form, move || {
            if email.with(|e| e.contains('@')) { Ok(()) } else { Err("Enter an email address".into()) }
        }),
    button("Sign up").primary().on_click(move || {
        if form.submit() {
            println!("signed up");
        }
    }),
));
# }
```

Settings-style forms put the labels in a column of their own. `form_grid` does that with one
rhythm: every row is at least the theme's `control_height` (36 px at the default spacing) tall,
so a switch takes the same room as a text field, and each label sits in the middle of its
control's first line. In a compact window the labels move above their controls.

```rust,no_run
# use deltaui::prelude::*;
# fn main() {
let (name, notify, volume) = (signal(String::new()), signal(true), signal(0.5));
let settings = form_grid()
    .row("Name", text_input(name))
    .row("Notifications", switch(notify))
    .row("Volume", slider(volume, 0.0..=1.0));
# }
```
