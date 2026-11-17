//! The desktop and web entry point (Android starts at `android_main` in lib.rs).

fn main() {
    deltaui::App::new("{{title}}")
        .run({{crate_name}}::app)
        .expect("could not start the app");
}
