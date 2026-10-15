fn main() {
    // Start in the system's language when the gallery has a catalog for it.
    gallery::init_i18n();
    deltaui::i18n::use_system_locale();
    deltaui::App::new("deltaui gallery")
        .size(980.0, 680.0)
        .run(gallery::app)
        .unwrap();
}
