//! The real program as an MCP server: JSON lines on stdin and stdout.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

#[test]
fn the_binary_speaks_mcp_over_stdio() {
    let dir = std::env::temp_dir().join(format!("theme-studio-stdio-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("theme.json");
    let _ = std::fs::remove_file(&file);

    let mut child = Command::new(env!("CARGO_BIN_EXE_theme-studio"))
        .arg("mcp")
        .arg(&file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let stdin = std::cell::RefCell::new(child.stdin.take().unwrap());
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |message: Value| -> Value {
        let mut stdin = stdin.borrow_mut();
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("not JSON: {e}: {line:?}"))
    };

    let r = ask(
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "0" } } }),
    );
    assert_eq!(r["result"]["serverInfo"]["name"], "deltaui-theme-studio");
    // A notification has no answer, so the next reply is the next request's.
    writeln!(
        stdin.borrow_mut(),
        "{}",
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
    )
    .unwrap();

    let r = ask(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
    let names: Vec<&str> = r["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for want in ["set_theme", "preview", "generate_palette", "check_contrast"] {
        assert!(names.contains(&want), "{names:?}");
    }

    let r = ask(
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
        "name": "generate_palette", "arguments": { "accent": "#e11d48", "mode": "light" } } }),
    );
    assert_eq!(r["id"], 3);
    assert_eq!(r["result"]["isError"], false, "{r}");

    let r = ask(
        json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {
        "name": "preview", "arguments": { "scene": "overview", "width": 600, "height": 400 } } }),
    );
    let image = r["result"]["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "image")
        .expect("an image");
    assert!(
        image["data"].as_str().unwrap().starts_with("iVBOR"),
        "a PNG in base64"
    );

    drop(stdin.into_inner());
    assert!(child.wait().unwrap().success());
    // The palette was written to the file the server was started with.
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["base"], "light");
    assert_eq!(saved["colors"]["accent"], "#e11d48");
    std::fs::remove_dir_all(&dir).unwrap();
}
