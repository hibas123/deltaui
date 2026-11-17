//! The app: one view tree for the desktop, the web and Android.

use deltaui::prelude::*;

/// The app's window content.
pub fn app() -> impl View {
    let count = signal(0);
    let name = signal(String::new());
    let greeting = move || {
        let name = name.get();
        if name.trim().is_empty() {
            "Hello!".to_string()
        } else {
            format!("Hello, {}!", name.trim())
        }
    };
    scroll(
        column((
            title("{{title}}"),
            muted("Edit src/lib.rs and run it again."),
            card(
                column((
                    field("Your name", text_input(name).placeholder("Ada")),
                    text(greeting).bold(),
                ))
                .style(|s| s.gap(12.0)),
            ),
            card(
                row((
                    button("−").on_click(move || count.update(|c| *c -= 1)),
                    text(move || count.get().to_string()).style(|s| s.min_width(40.0)),
                    button("+")
                        .primary()
                        .on_click(move || count.update(|c| *c += 1)),
                ))
                .style(|s| s.gap(12.0)),
            ),
        ))
        .style(|s| s.gap(16.0).padding(24.0).fill_width().max_width(640.0)),
    )
}

/// Android's entry point: the activity (`DeltauiActivity`) loads this library and calls it.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(activity: deltaui::android::AndroidApp) {
    deltaui::android::init(activity);
    App::new("{{title}}").run(app).expect("could not start the app");
}
