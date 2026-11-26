//! A transparent window with optional background blur: the theme's background gets an alpha,
//! so what is behind the window shows through (blurred, where the platform supports it).

use deltaui::prelude::*;

fn glass() -> impl View {
    let blur = signal(true);
    let opacity = signal(0.7);
    let window = use_window();

    // Blur is switched with the window handle; the opacity is the theme background's alpha.
    effect(move || window.set_blur(blur.get()));
    effect(move || {
        let alpha = opacity.get() as f32;
        update_theme(|t| t.background = t.background.with_alpha(alpha));
    });

    ui! {
        column(align: Align::Start) {
            style { padding: 24.0, gap: 16.0 },
            text("Glass").font_size(28.0).bold(),
            paragraph("Move this window over something colorful.",
                style: { color: theme().text_muted },
            ),
            row {
                style { gap: 12.0 },
                switch(blur),
                text("Blur the background"),
            },
            row {
                style { gap: 12.0 },
                text("Opacity"),
                slider(opacity, 0.2..=1.0, step: 0.05, style: { width: 200.0 }),
                text("{opacity:.2}"),
            },
        }
    }
}

fn main() {
    App::new("Glass")
        .size(420.0, 260.0)
        .transparent(true)
        .blur(true)
        .run(glass)
        .unwrap();
}
