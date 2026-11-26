//! Menus, tabs, tooltips, toasts.

use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Align3 {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum TabEntries {
    General,
    Appearance,
    About,
}

pub fn menus() -> impl View {
    let log = signal(String::from("nothing yet"));
    let word_wrap = signal(true);
    let align = signal(Align3::Left);
    let tab = signal(TabEntries::General);
    let say = move |what: &'static str| move || log.set(what.into());
    let wrap_text = move || if word_wrap.get() { "on" } else { "off" };
    ui! {
        page("Menus & tabs", "Menus, SVG icons, tooltips, toasts and tabs.") {
            column(align: Align::Start) {
                style { gap: 16.0 },
                card(style: { padding: 4.0 }) {
                    menu_bar()
                        .menu("File", move || {
                            menu()
                                .item(
                                    menu_item("Save")
                                        .icon(Icon::svg(ICON_SAVE))
                                        .shortcut(Shortcut::cmd_or_ctrl("s")),
                                    say("save"),
                                )
                                .item(
                                    menu_item("Find")
                                        .icon(Icon::svg(ICON_SEARCH))
                                        .shortcut(Shortcut::cmd_or_ctrl("f")),
                                    say("find"),
                                )
                                .item(menu_item("Open…").shortcut(Shortcut::cmd_or_ctrl("o")), say("open"))
                                .submenu("Open recent", move || {
                                    menu().item("notes.md", say("notes.md")).item("plan.md", say("plan.md"))
                                })
                                .separator()
                                .item(menu_item("Close").disabled(true), say("close"))
                        })
                        .menu("Edit", move || {
                            menu()
                                .item(menu_item("Undo").shortcut(Shortcut::cmd_or_ctrl("z")), say("undo"))
                                .item(
                                    menu_item("Redo").shortcut(Shortcut::cmd_or_ctrl("z").shift()),
                                    say("redo"),
                                )
                        })
                        .menu("View", move || {
                            menu()
                                .check("Word wrap", word_wrap)
                                .separator()
                                .submenu("Align", move || {
                                    menu()
                                        .radio("Left", align, Align3::Left)
                                        .radio("Center", align, Align3::Center)
                                        .radio("Right", align, Align3::Right)
                                })
                        })
                },
                wrap(gap: 12.0) {
                    card(context_menu: move || {
                        menu()
                            .item(menu_item("Save").icon(Icon::svg(ICON_SAVE)), say("save"))
                            .item("Copy", say("copy"))
                            .item("Paste", say("paste"))
                            .item(menu_item("Delete").icon(Icon::svg(ICON_TRASH)), say("delete"))
                            .separator()
                            .check("Word wrap", word_wrap)
                    }) {
                        text("Right-click me (or long-press, or Menu key)").wrap()
                    },
                    menu_button("Export", move || {
                        menu().item("PNG", say("export png")).item("SVG", say("export svg"))
                    }),
                    button("Hover me", tooltip: "Tooltips also show on keyboard focus"),
                },
                text("Last action: {log} · word wrap {wrap_text()} · align {align.get():?}",
                    style: { color: theme().text_muted },
                ).wrap(),
                wrap(gap: 8.0) {
                    icon_label_button(ICON_SAVE, "Save").on_click(|| toast("Saved")),
                    icon_label_button(ICON_TRASH, "Delete", style: {
                        color: theme().danger,
                        hovered { background: theme().control_hover },
                    }),
                    button(tooltip: "Search") { svg_icon(ICON_SEARCH, style: { size: (18.0, 18.0) }) },
                    deltaui::svg(LOGO).height(32.0).alt("deltaui logo"),
                },
                wrap(gap: 8.0) {
                    button("Info toast", on_click: || toast("Saved to notes.md")),
                    button("Success", on_click: || toast(Toast::success("Upload finished"))),
                    button("With action", on_click: move || {
                        toast(Toast::new("3 files deleted").action("Undo", say("undo delete")))
                    }),
                    button("Error", on_click: || toast(Toast::error("Couldn't reach the server"))),
                },
                card(style: { width: cap(520.0) }) {
                    tabs(tab)
                        .tab(TabEntries::General, "General", || {
                            let name = signal(String::from("Ada"));
                            ui! {
                                column {
                                    style { gap: 6.0, padding_xy: (0.0, 8.0) },
                                    text("Display name"),
                                    text_input(name),
                                }
                            }
                        })
                        .tab(TabEntries::Appearance, "Appearance", || ui! {
                            paragraph("Panels are built when first shown and keep their state.",
                                style: { padding_xy: (0.0, 8.0) },
                            )
                        })
                        .tab(TabEntries::About, "About", || ui! {
                            text("deltaui gallery", style: { padding_xy: (0.0, 8.0) })
                        })
                },
            }
        }
    }
}
