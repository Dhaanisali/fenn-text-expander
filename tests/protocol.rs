use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn drives_the_windows_executable_over_fenn_stdio() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let folder = std::env::temp_dir().join(format!("text-expander-stdio-{unique}"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_fenn-text-expander"))
        .env("FENN_DATA_DIR", &folder)
        .env("FENN_TEST_NO_KEYBOARD", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let event = |id: &str, kind: &str, value: Value| json!({"type":"event","id":id,"kind":kind,"value":value});
    {
        let mut input = child.stdin.take().unwrap();
        for message in [
            json!({"type":"hello"}),
            json!({"type":"layout","target":"tile","width":260,"height":104}),
            json!({"type":"layout","target":"tile","width":104.0,"height":88.0}),
            json!({"type":"layout","target":"tile","width":104.0,"height":0.0}),
            json!({"type":"layout","target":"tile","width":104.0,"height":36.0}),
            json!({"type":"page_open"}),
            event("go:categories", "click", Value::Null),
            event("go:settings", "click", Value::Null),
            event("go:export", "click", Value::Null),
            event("go:import", "click", Value::Null),
            event("go:home", "click", Value::Null),
            event("new", "click", Value::Null),
            event("f:shortcut", "change", json!("/rusttest")),
            event("ln:0", "change", json!("Hello from Rust")),
            event("save", "click", Value::Null),
            event("q", "change", json!("rusttest")),
            json!({"type":"shutdown"}),
        ] {
            writeln!(input, "{message}").unwrap();
        }
    }
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    let raw = String::from_utf8(result.stdout).unwrap();
    let messages: Vec<Value> = raw
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for page in ["categories", "settings", "export", "import"] {
        assert!(
            messages
                .iter()
                .any(|msg| msg["type"] == "page" && msg["view"]["id"] == page),
            "missing {page}"
        );
    }
    let tiles: Vec<_> = messages
        .iter()
        .filter(|msg| msg["type"] == "tile")
        .map(|msg| &msg["view"])
        .collect();
    assert_eq!(tiles[0]["type"], "canvas", "compact before layout");
    assert_eq!(tiles[2]["children"][1]["text"], "Text Expander", "2×2 tile");
    assert_eq!(tiles[3], tiles[0], "return to 2×1 after floating-point layout");
    assert!(!messages.iter().any(|msg| msg["type"] == "log"), "{raw}");
    assert!(raw.contains("edit:new"));
    assert!(raw.contains("Saved /rusttest."));
    let snippets: Value =
        serde_json::from_slice(&std::fs::read(folder.join("snippets.json")).unwrap()).unwrap();
    assert!(
        snippets
            .as_array()
            .unwrap()
            .iter()
            .any(|snippet| snippet["shortcut"] == "/rusttest"
                && snippet["text"] == "Hello from Rust")
    );
    std::fs::remove_dir_all(folder).unwrap();
}
