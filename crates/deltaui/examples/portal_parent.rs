//! Run with an exported portal identifier, e.g. `portal_parent wayland:...`.
//! The exporting application must keep its toplevel and export alive.

use deltaui::prelude::*;

fn main() {
    let parent = std::env::args()
        .nth(1)
        .expect("expected a portal parent identifier");
    App::new("DeltaUI portal dialog")
        .size(420.0, 180.0)
        .run(move || {
            let dialog = use_window();
            deltaui::on_first_frame(move || match dialog.set_transient_parent(&parent, true) {
                Ok(()) => println!("Parent attached"),
                Err(error) => {
                    eprintln!("Cannot attach dialog: {error:?}");
                    dialog.close();
                }
            });
            button("Close dialog").on_click(move || dialog.close())
        })
        .unwrap();
}
