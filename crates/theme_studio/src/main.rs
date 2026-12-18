//! `theme-studio`: the editor window, the MCP server and a renderer, in one program.

use std::path::PathBuf;
use std::process::ExitCode;

use theme_studio::doc::ThemeDoc;
use theme_studio::mcp::Server;
use theme_studio::preview::{self, Options, Scene};

const HELP: &str = "\
theme-studio: edit a deltaui theme

USAGE
  theme-studio [FILE]                 the editor window; FILE is saved to automatically
  theme-studio mcp [FILE]             an MCP server on stdin/stdout (set parameters, render previews)
  theme-studio render FILE OUT.png [SCENE] [WIDTHxHEIGHT]
                                      draws a theme file as a PNG, without a window
  theme-studio --help

FILE is a theme file (JSON, see Theme::from_json); it is created by the first change if it does
not exist. The window and the MCP server can work on the same FILE at the same time: each sees
the other's changes. SCENE is one of: overview, forms, data, overlays, palette.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h" | "help") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("mcp") => run(|| {
            let server = Server::new(args.get(1).map(PathBuf::from))?;
            server.run_stdio().map_err(|e| e.to_string())
        }),
        Some("render") => run(|| render(&args[1..])),
        Some(path) if !path.starts_with('-') => run(|| gui(Some(PathBuf::from(path)))),
        None => run(|| gui(None)),
        Some(flag) => {
            eprintln!("unknown option `{flag}`\n\n{HELP}");
            ExitCode::FAILURE
        }
    }
}

fn run(f: impl FnOnce() -> Result<(), String>) -> ExitCode {
    match f() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("theme-studio: {e}");
            ExitCode::FAILURE
        }
    }
}

fn gui(path: Option<PathBuf>) -> Result<(), String> {
    deltaui::App::new("deltaui theme studio")
        .app_id("deltaui-theme-studio")
        .size(1360.0, 860.0)
        .run(move || theme_studio::gui::app(path))
        .map_err(|e| e.to_string())
}

fn render(args: &[String]) -> Result<(), String> {
    let [file, out, rest @ ..] = args else {
        return Err("usage: theme-studio render FILE OUT.png [SCENE] [WIDTHxHEIGHT]".into());
    };
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {file}: {e}"))?;
    let doc = ThemeDoc::parse(&text)?;
    let mut options = Options::default();
    for arg in rest {
        if let Some(scene) = Scene::by_name(arg) {
            options.scene = scene;
        } else if let Some((w, h)) = arg.split_once('x') {
            options.width = Some(w.parse().map_err(|_| format!("bad width in `{arg}`"))?);
            options.height = Some(h.parse().map_err(|_| format!("bad height in `{arg}`"))?);
        } else {
            return Err(format!("`{arg}` is neither a scene nor WIDTHxHEIGHT"));
        }
    }
    let image = preview::render(&doc.theme(), &options)?;
    std::fs::write(out, preview::png(&image)).map_err(|e| format!("cannot write {out}: {e}"))?;
    println!("{out}: {}×{} px", image.width(), image.height());
    Ok(())
}
