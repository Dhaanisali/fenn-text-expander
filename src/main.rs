use fenn_text_expander::store::{ImportMode, ImportPlan, Store, valid_format};
use fenn_text_expander::views::{self, Editor, EngineStatus, Home, ImportPreview, Settings};
use fenn_text_expander::windows_desk::{Desk, DeskEvent, SearchRow};
use fenn_text_expander::windows_keyboard::{Config, Keyboard, Snippet};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Home,
    Editor,
    Categories,
    Settings,
    Import,
    Export,
}

struct Controller {
    store: Store,
    page: Page,
    back: Page,
    shown: usize,
    width: u32,
    height: u32,
    page_open: bool,
    query: String,
    category: Option<String>,
    draft: Value,
    error: Option<String>,
    message: Option<(String, bool)>,
    confirm: Option<String>,
    names: HashMap<String, String>,
    new_category: String,
    date_custom: String,
    time_custom: String,
    excluded_input: String,
    import_path: String,
    import_mode: ImportMode,
    plan: Option<ImportPlan>,
    selected: HashSet<String>,
    export_dir: PathBuf,
    last_export: Option<PathBuf>,
    latest_export: Option<(PathBuf, String)>,
    keyboard: Option<Keyboard>,
    desk: Option<Desk>,
    hotkeys_taken: Vec<String>,
    paused: bool,
    keyboard_error: Option<String>,
    expanded: Sender<String>,
    keyboard_enabled: bool,
    sent: HashMap<&'static str, Value>,
}

impl Controller {
    fn new(
        mut store: Store,
        export_dir: PathBuf,
        expanded: Sender<String>,
        keyboard_enabled: bool,
    ) -> io::Result<Self> {
        let settings = store.edit("settings").expect("known settings record");
        settings["enabled"] = settings["start_on"].clone();
        store.flush()?;
        Ok(Self {
            store,
            export_dir,
            page: Page::Home,
            back: Page::Home,
            shown: 40,
            width: 104,
            height: 36,
            page_open: false,
            query: String::new(),
            category: None,
            draft: Value::Null,
            error: None,
            message: None,
            confirm: None,
            names: HashMap::new(),
            new_category: String::new(),
            date_custom: String::new(),
            time_custom: String::new(),
            excluded_input: String::new(),
            import_path: String::new(),
            import_mode: ImportMode::Skip,
            plan: None,
            selected: HashSet::new(),
            last_export: None,
            latest_export: None,
            keyboard: None,
            desk: None,
            hotkeys_taken: Vec::new(),
            paused: false,
            keyboard_error: None,
            expanded,
            keyboard_enabled,
            sent: HashMap::new(),
        })
    }

    fn go(&mut self, page: Page) {
        self.page = page;
        self.confirm = None;
        self.message = None;
        match page {
            Page::Home => self.shown = 40,
            Page::Categories => self.names.clear(),
            Page::Import => {
                self.latest_export = std::fs::read_dir(&self.export_dir)
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
                    .filter_map(|entry| {
                        Some((entry.path(), entry.metadata().ok()?.modified().ok()?))
                    })
                    .max_by_key(|(_, when)| *when)
                    .map(|(path, when)| {
                        (
                            path,
                            chrono::DateTime::<chrono::Local>::from(when)
                                .format("%d %b, %H:%M")
                                .to_string(),
                        )
                    });
            }
            _ => {}
        }
    }

    fn open_editor(&mut self, saved: Option<Value>) {
        self.draft = if let Some(mut saved) = saved {
            saved["lines"] = json!(
                saved["text"]
                    .as_str()
                    .unwrap_or_default()
                    .split('\n')
                    .take(60)
                    .collect::<Vec<_>>()
            );
            saved
        } else {
            let category = self
                .category
                .as_deref()
                .filter(|id| {
                    self.category_entries()
                        .iter()
                        .any(|entry| entry["id"] == *id)
                })
                .unwrap_or("custom");
            json!({"id":null,"name":"","shortcut":"/","lines":[""],"category":category,
                "description":"","enabled":true,"pinned":false,"personal":false})
        };
        self.back = if self.page == Page::Editor {
            Page::Home
        } else {
            self.page
        };
        self.go(Page::Editor);
        self.error = None;
    }

    fn category_entries(&self) -> &[Value] {
        self.store
            .get("categories")
            .as_array()
            .map_or(&[], Vec::as_slice)
    }

    fn setting(&mut self, key: &str, value: Value) {
        self.store.edit("settings").expect("known settings record")[key] = value;
    }

    fn event(&mut self, event: &Value, out: &mut impl Write) -> io::Result<bool> {
        let id = event["id"].as_str().unwrap_or_default();
        let (head, arg) = id.split_once(':').unwrap_or((id, ""));
        let value = &event["value"];
        let text = value.as_str().unwrap_or_default();
        let submit = event["kind"] == "submit";
        let index = || {
            value["index"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0)
        };
        match head {
            "go" => match arg {
                "home" => self.go(Page::Home),
                "categories" => self.go(Page::Categories),
                "settings" => self.go(Page::Settings),
                "import" => self.go(Page::Import),
                "export" => self.go(Page::Export),
                _ => return Ok(false),
            },
            "q" => {
                self.query = text.chars().take(80).collect();
                self.shown = 40;
            }
            "cat" => {
                let choice = index();
                self.category = match choice {
                    0 => None,
                    1 => Some("pinned".into()),
                    2 => Some("recent".into()),
                    n => self
                        .category_entries()
                        .get(n - 3)
                        .and_then(|entry| entry["id"].as_str())
                        .map(str::to_owned),
                };
                self.shown = 40;
                self.confirm = None;
            }
            "more" => self.shown = self.shown.saturating_add(40),
            "new" => self.open_editor(None),
            "edit" => {
                if let Some(snippet) = self.store.snippet(arg).cloned() {
                    self.open_editor(Some(snippet));
                }
            }
            "dup" if self.page == Page::Editor => {
                if let Some(copy) = self.draft["id"]
                    .as_str()
                    .and_then(|id| self.store.duplicate(id))
                {
                    let shortcut = copy["shortcut"].as_str().unwrap_or_default();
                    let message = format!(
                        "Duplicated as {shortcut}. Change the shortcut if you like, then Save."
                    );
                    self.open_editor(Some(copy));
                    self.message = Some((message, false));
                }
            }
            "cancel" => self.go(self.back),
            "enabled" => {
                let on = value
                    .as_bool()
                    .unwrap_or(self.store.get("settings")["enabled"] != true);
                self.setting("enabled", json!(on));
                self.paused = false;
                self.message = None;
            }
            "on" => {
                if let Some(on) = value.as_bool() {
                    self.store.snippet_flag(arg, "enabled", on);
                }
            }
            "pin" if event["kind"].is_null() || event["kind"] == "click" => {
                if let Some(entry) = self.store.snippet(arg) {
                    self.store
                        .snippet_flag(arg, "pinned", entry["pinned"] != true);
                }
            }
            "del" | "cdel" => self.confirm = Some(id.into()),
            "delno" | "cdelno" | "resetno" | "clearno" => self.confirm = None,
            "delyes" if self.confirm.as_deref() == Some(&format!("del:{arg}")) => {
                let deleted = self.store.delete_snippet(arg);
                self.go(self.back);
                if let Some(deleted) = deleted {
                    self.message = Some((
                        format!(
                            "Deleted {}.",
                            deleted["shortcut"].as_str().unwrap_or_default()
                        ),
                        false,
                    ));
                }
            }
            "f" if self.page == Page::Editor => match arg {
                "name" | "shortcut" | "description" => {
                    let limit = if arg == "description" { 200 } else { 60 };
                    self.draft[arg] = json!(text.chars().take(limit).collect::<String>());
                    return Ok(submit);
                }
                "enabled" | "pinned" if value.is_boolean() => self.draft[arg] = value.clone(),
                _ => return Ok(false),
            },
            "ln" | "lnadd" | "lndel" | "tok" if self.page == Page::Editor => {
                let Some(lines) = self.draft["lines"].as_array_mut() else {
                    return Ok(false);
                };
                let position = arg
                    .parse::<usize>()
                    .ok()
                    .filter(|position| *position < lines.len());
                match head {
                    "ln" => {
                        let Some(position) = position else {
                            return Ok(false);
                        };
                        if submit && lines.len() < 60 {
                            lines.insert(position + 1, json!(""));
                        } else if !submit {
                            lines[position] = json!(text.chars().take(2000).collect::<String>());
                            return Ok(false);
                        }
                    }
                    "lnadd" if lines.len() < 60 => lines.push(json!("")),
                    "lndel" if lines.len() > 1 => {
                        if let Some(position) = position {
                            lines.remove(position);
                        }
                    }
                    "tok"
                        if matches!(
                            arg,
                            "date" | "time" | "datetime" | "cursor" | "clipboard" | "ask"
                        ) =>
                    {
                        if (arg != "cursor"
                            || !lines.iter().any(|line| {
                                line.as_str().is_some_and(|line| line.contains("{cursor}"))
                            }))
                            && let Some(line) = lines.last_mut()
                        {
                            let text = line.as_str().unwrap_or_default();
                            let space = if text.is_empty() || text.ends_with(' ') {
                                ""
                            } else {
                                " "
                            };
                            let marker = if arg == "ask" { "ask:Name" } else { arg };
                            *line = json!(format!("{text}{space}{{{marker}}}"));
                        }
                    }
                    _ => {}
                }
            }
            "dcat" if self.page == Page::Editor => {
                if let Some(entry) = self.category_entries().get(index()) {
                    self.draft["category"] = entry["id"].clone();
                }
            }
            "save" if self.page == Page::Editor => {
                let lines = self.draft["lines"]
                    .as_array()
                    .map_or(&[][..], Vec::as_slice);
                let text = lines
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                self.draft["text"] = json!(text.trim_matches('\n'));
                let id = self.draft["id"].as_str();
                match self.store.save_snippet(&self.draft, id) {
                    Ok(id) => {
                        let shortcut = self
                            .store
                            .snippet(&id)
                            .and_then(|entry| entry["shortcut"].as_str())
                            .unwrap_or_default();
                        let message = format!("Saved {shortcut}.");
                        self.go(self.back);
                        self.message = Some((message, false));
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            "cname" => {
                let saved = self
                    .category_entries()
                    .iter()
                    .find(|entry| entry["id"] == arg)
                    .and_then(|entry| entry["name"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                let draft: String = text.chars().take(40).collect();
                let redraw =
                    (saved != draft) != self.names.get(arg).is_some_and(|name| *name != saved);
                self.names.insert(arg.into(), draft);
                if submit {
                    self.save_category(Some(arg));
                } else {
                    return Ok(redraw);
                }
            }
            "cren" => self.save_category(Some(arg)),
            "cundo" => {
                self.names.remove(arg);
            }
            "cnew" => {
                self.new_category = text.chars().take(40).collect();
                if submit {
                    self.save_category(None);
                } else {
                    return Ok(false);
                }
            }
            "cadd" => self.save_category(None),
            "cview" => {
                self.category = Some(arg.into());
                self.go(Page::Home);
            }
            "cen" => {
                if let (Some(enabled), Some(entries)) = (
                    value.as_bool(),
                    self.store.edit("categories").and_then(Value::as_array_mut),
                ) && let Some(entry) = entries.iter_mut().find(|entry| entry["id"] == arg)
                {
                    entry["enabled"] = json!(enabled);
                }
            }
            "cdelyes" if self.confirm.as_deref() == Some(&format!("cdel:{arg}")) => {
                self.confirm = None;
                if let Some(moved) = self.store.delete_category(arg) {
                    if self.category.as_deref() == Some(arg) {
                        self.category = None;
                    }
                    self.message =
                        Some((format!("Category deleted. Moved {moved} snippets."), false));
                }
            }
            "start_on" | "hotkey" if value.is_boolean() => {
                let key = match (head, arg) {
                    ("start_on", _) => "start_on",
                    ("hotkey", "search") => "hotkey_search",
                    ("hotkey", "pause") => "hotkey_pause",
                    _ => return Ok(false),
                };
                self.setting(key, value.clone());
            }
            "trig" if value.is_boolean() && matches!(arg, "space" | "tab" | "enter") => {
                let mut triggers = self.store.get("settings")["triggers"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                triggers.retain(|trigger| trigger != arg);
                if value == true {
                    triggers.push(json!(arg));
                }
                if triggers.is_empty() {
                    self.message = Some(("Keep at least one trigger.".into(), true));
                } else {
                    self.setting("triggers", json!(triggers));
                    self.message = None;
                }
            }
            "df" | "tf" => {
                let list: &[&str] = if head == "df" {
                    &["%d/%m/%Y", "%m/%d/%Y", "%Y-%m-%d", "%d %b %Y", "%b %d, %Y"]
                } else {
                    &["%I:%M %p", "%H:%M", "%I:%M:%S %p", "%H:%M:%S"]
                };
                if let Some(format) = list.get(index()) {
                    self.set_format(head == "df", format);
                }
            }
            "dfc" | "tfc" | "dfset" | "tfset" => {
                let is_date = head.starts_with('d');
                let draft = if is_date {
                    &mut self.date_custom
                } else {
                    &mut self.time_custom
                };
                if matches!(head, "dfc" | "tfc") {
                    *draft = text.chars().take(80).collect();
                    if !submit {
                        return Ok(false);
                    }
                }
                let format = draft.clone();
                self.set_format(is_date, &format);
            }
            "exin" | "exadd" => {
                if head == "exin" {
                    self.excluded_input = text.chars().take(80).collect();
                    if !submit {
                        return Ok(false);
                    }
                }
                let name = self.excluded_input.trim().to_lowercase();
                if name.ends_with(".exe") && !name.contains(['/', '\\']) {
                    let mut excluded = self.store.get("settings")["excluded"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    if !excluded.iter().any(|entry| *entry == name) && excluded.len() < 100 {
                        excluded.push(json!(name));
                        self.setting("excluded", json!(excluded));
                    }
                    self.excluded_input.clear();
                    self.message = None;
                } else {
                    self.message = Some(("Enter a program name ending in .exe.".into(), true));
                }
            }
            "exdel" => {
                let mut excluded = self.store.get("settings")["excluded"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                if let Some(index) = arg
                    .parse::<usize>()
                    .ok()
                    .filter(|index| *index < excluded.len())
                {
                    excluded.remove(index);
                    self.setting("excluded", json!(excluded));
                }
            }
            "restore" => {
                let count = self.store.restore_builtins(false);
                self.message = Some((format!("Restored {count} built-in snippets."), false));
            }
            "resetyes" if self.confirm.as_deref() == Some("reset") => {
                let count = self.store.restore_builtins(true);
                self.confirm = None;
                self.message = Some((format!("Reset {count} built-in snippets."), false));
            }
            "reset" | "clear" => self.confirm = Some(head.into()),
            "clearyes" if self.confirm.as_deref() == Some("clear") => {
                self.store.clear_usage();
                self.confirm = None;
                self.message = Some(("Usage history cleared.".into(), false));
            }
            "xsel" if !arg.is_empty() => {
                if value == true {
                    self.selected.insert(arg.into());
                } else {
                    self.selected.remove(arg);
                }
            }
            "xall" | "xsel" => self.write_export(head == "xsel"),
            "xopen" if self.last_export.is_some() => {
                emit(out, &json!({"type":"open","target":self.export_dir}))?;
                return Ok(false);
            }
            "ipath" | "ipreview" | "ilatest" => {
                if head == "ipath" {
                    self.import_path = text.chars().take(400).collect();
                    if !submit {
                        return Ok(false);
                    }
                }
                if head == "ilatest" {
                    let Some((path, _)) = &self.latest_export else {
                        return Ok(false);
                    };
                    self.import_path = path.to_string_lossy().into_owned();
                }
                self.read_import();
            }
            "imode" => {
                self.import_mode = match index() {
                    1 => ImportMode::Replace,
                    2 => ImportMode::Rename,
                    _ => ImportMode::Skip,
                }
            }
            "icancel" => {
                self.plan = None;
                self.message = None;
            }
            "igo" => {
                if let Some(plan) = self.plan.take() {
                    let result = self.store.apply_import(plan, self.import_mode);
                    let mut parts = vec![format!("added {}", result.added)];
                    if result.replaced > 0 {
                        parts.push(format!("replaced {}", result.replaced));
                    }
                    if result.skipped > 0 {
                        parts.push(format!("skipped {}", result.skipped));
                    }
                    self.message = Some((format!("Import done: {}.", parts.join(", ")), false));
                }
            }
            _ => return Ok(false),
        }
        self.store.flush()?;
        self.sync_keyboard();
        self.sync_desk();
        Ok(true)
    }

    fn save_category(&mut self, id: Option<&str>) {
        let name = id
            .and_then(|id| self.names.get(id))
            .unwrap_or(&self.new_category);
        match self.store.save_category(name, id) {
            Ok(_) => {
                if let Some(id) = id {
                    self.names.remove(id);
                } else {
                    self.new_category.clear();
                }
                self.message = None;
            }
            Err(error) => self.message = Some((error.into(), true)),
        }
    }

    fn set_format(&mut self, date: bool, format: &str) {
        let format = format.trim();
        if valid_format(format) {
            self.setting(
                if date { "date_format" } else { "time_format" },
                json!(format),
            );
            self.message = None;
        } else {
            self.message = Some(("Enter a valid date or time format.".into(), true));
        }
    }

    fn write_export(&mut self, selected: bool) {
        if selected && self.selected.is_empty() {
            self.message = Some(("Pick at least one category first.".into(), true));
            return;
        }
        let date = chrono::Local::now().naive_local();
        let export = self
            .store
            .export_data(selected.then_some(&self.selected), date);
        let path = self
            .export_dir
            .join(date.format("snippets-%Y%m%d-%H%M%S.json").to_string());
        let result = (|| -> io::Result<()> {
            std::fs::create_dir_all(&self.export_dir)?;
            let file = std::fs::File::options()
                .create_new(true)
                .write(true)
                .open(&path)?;
            serde_json::to_writer_pretty(file, &export)?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.last_export = Some(path);
                let count = export["snippets"].as_array().map_or(0, Vec::len);
                self.message = Some((format!("Exported {count} snippets."), false));
            }
            Err(error) => self.message = Some((format!("Couldn't save the file: {error}"), true)),
        }
    }

    fn read_import(&mut self) {
        use std::io::Read;
        let path = self.import_path.trim().trim_matches('"').trim_matches('\'');
        self.plan = None;
        if path.is_empty() {
            self.message = Some(("Paste the path of a .json file first.".into(), true));
            return;
        }
        let result = (|| -> Result<ImportPlan, String> {
            const LIMIT: u64 = 20 * 1024 * 1024;
            let file = std::fs::File::open(path)
                .map_err(|error| format!("Couldn't open the file: {error}"))?;
            let mut bytes = Vec::new();
            file.take(LIMIT + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("Couldn't open the file: {error}"))?;
            if bytes.len() as u64 > LIMIT {
                return Err("That file is larger than 20 MB.".into());
            }
            let value =
                serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
                    .map_err(|_| "That file isn't valid JSON.")?;
            self.store.parse_import(&value).map_err(str::to_owned)
        })();
        match result {
            Ok(plan) => {
                self.plan = Some(plan);
                self.import_mode = ImportMode::Skip;
                self.message = None;
            }
            Err(error) => self.message = Some((error, true)),
        }
    }

    fn update(&mut self, message: &Value, out: &mut impl Write) -> io::Result<bool> {
        match message["type"].as_str().unwrap_or_default() {
            "shutdown" => {
                self.store.flush()?;
                return Ok(false);
            }
            "page_open" => self.page_open = true,
            "page_close" => {
                self.page_open = false;
                self.confirm = None;
                self.message = None;
                if !matches!(self.page, Page::Editor | Page::Import) {
                    self.page = Page::Home;
                }
                return Ok(true);
            }
            "layout" if message["target"] == "tile" => {
                // Fenn reports logical dimensions as floating-point numbers.
                let dimension = |value: &Value| {
                    value
                        .as_f64()
                        .filter(|size| (1.0..=f64::from(u32::MAX)).contains(size))
                        .map(|size| size as u32)
                };
                if let (Some(width), Some(height)) =
                    (dimension(&message["width"]), dimension(&message["height"]))
                {
                    self.width = width;
                    self.height = height;
                }
            }
            "hotkey" => emit(out, &json!({"type":"show"}))?,
            "event" => {
                if !self.event(message, out)? {
                    return Ok(true);
                }
            }
            "hello" | "theme" => {}
            _ => return Ok(true),
        }
        self.draw(out)?;
        Ok(true)
    }

    fn sync_desk(&self) {
        let Some(desk) = &self.desk else {
            return;
        };
        let settings = self.store.get("settings");
        desk.keys(
            settings["hotkey_pause"] == true,
            settings["hotkey_search"] == true,
        );
        let supported: HashSet<_> = self
            .store
            .active_shortcuts()
            .into_iter()
            .map(|(_, id)| id)
            .collect();
        let recent = self.store.search("", Some("recent"));
        let recent_ids: HashSet<_> = recent
            .iter()
            .filter_map(|entry| entry["id"].as_str())
            .collect();
        let date = chrono::Local::now().naive_local();
        let rows = recent
            .iter()
            .copied()
            .chain(self.store.search("", None).into_iter().filter(|entry| {
                entry["id"]
                    .as_str()
                    .is_none_or(|id| !recent_ids.contains(id))
            }))
            .filter_map(|entry| {
                let id = entry["id"].as_str()?;
                if !supported.contains(id) {
                    return None;
                }
                let shortcut = entry["shortcut"].as_str()?;
                let text = entry["text"].as_str()?;
                let preview = fenn_text_expander::store::fill_date_tokens(text, settings, date)
                    .replace("{cursor}", "|");
                let preview = preview.split_whitespace().collect::<Vec<_>>().join(" ");
                let preview = if preview.chars().count() > 70 {
                    preview.chars().take(69).chain(['…']).collect()
                } else {
                    preview
                };
                let color = match entry["category"].as_str().unwrap_or_default() {
                    "everyday" => 0x4EA8FF,
                    "business" => 0xE3A008,
                    "developer" => 0x3FB950,
                    "special" => 0xD66BFF,
                    "custom" => 0xFF7A59,
                    _ => 0x8B95A7,
                };
                let query = ["shortcut", "name", "text", "description"]
                    .into_iter()
                    .filter_map(|key| entry[key].as_str())
                    .map(str::to_lowercase)
                    .collect::<Vec<_>>()
                    .join("\0");
                Some(SearchRow {
                    id: id.into(),
                    shortcut: shortcut.into(),
                    preview,
                    color,
                    query,
                })
            })
            .collect();
        desk.rows(rows);
    }

    fn desk_event(&mut self, event: DeskEvent, out: &mut impl Write) -> io::Result<()> {
        match event {
            DeskEvent::Pause => {
                let on = self.store.get("settings")["enabled"] != true;
                self.setting("enabled", json!(on));
                self.paused = !on;
                self.message = None;
                self.store.flush()?;
                self.sync_keyboard();
                self.draw(out)?;
            }
            DeskEvent::HotkeysTaken(keys) => {
                self.hotkeys_taken = keys;
                self.draw(out)?;
            }
            DeskEvent::Pick { id, window } => {
                if let Some(desk) = &self.desk
                    && let Some(snippet) = self.store.snippet(&id)
                    && let Some(text) = snippet["text"].as_str().filter(|text| !text.is_empty())
                {
                    let settings = self.store.get("settings");
                    let template = fenn_text_expander::store::fill_date_tokens(
                        text,
                        settings,
                        chrono::Local::now().naive_local(),
                    );
                    let excluded = settings["excluded"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                    fenn_text_expander::windows_keyboard::insert_selected(
                        id,
                        window,
                        template,
                        excluded,
                        desk.handle(),
                        self.expanded.clone(),
                    );
                }
            }
        }
        Ok(())
    }

    fn sync_keyboard(&mut self) {
        let settings = self.store.get("settings");
        if !self.keyboard_enabled || settings["enabled"] != true {
            self.keyboard = None;
            self.keyboard_error = None;
            return;
        }
        let snippets = self
            .store
            .active_shortcuts()
            .into_iter()
            .filter_map(|(_, id)| {
                let record = self.store.snippet(&id)?;
                let snippet = Snippet {
                    shortcut: record["shortcut"].as_str()?.into(),
                    template: record["text"].as_str()?.into(),
                };
                Some((id, snippet))
            })
            .collect();
        let excluded = settings["excluded"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let config = Config {
            settings: settings.clone(),
            snippets,
            excluded,
        };
        if let Some(keyboard) = &self.keyboard {
            keyboard.configure(config);
        } else if self.keyboard_error.is_none() {
            match Keyboard::start(
                config,
                self.expanded.clone(),
                self.desk.as_ref().map(Desk::handle),
            ) {
                Ok(keyboard) => self.keyboard = Some(keyboard),
                Err(error) => {
                    self.keyboard_error =
                        Some(format!("Windows refused the keyboard hook ({error})."))
                }
            }
        }
    }

    fn draw(&mut self, out: &mut impl Write) -> io::Result<()> {
        let now = chrono::Local::now();
        let enabled = self.store.get("settings")["enabled"] == true;
        let active = self.keyboard.as_ref().is_some_and(Keyboard::ready);
        let error = self.keyboard_error.clone();
        let status = || match (enabled, active, error.as_deref()) {
            (false, _, _) => EngineStatus::Off,
            (_, _, Some(error)) => EngineStatus::Stopped(error),
            (_, true, _) => EngineStatus::On,
            _ => EngineStatus::Starting,
        };
        let view = views::tile(
            &self.store,
            status(),
            self.width,
            self.height,
            now.timestamp() as f64,
        );
        self.send("tile", json!({"type":"tile","view":view}), out)?;
        let badge = if self.paused {
            json!({"kind":"glyph","icon":"pause-circle"})
        } else {
            Value::Null
        };
        self.send("badge", json!({"type":"badge","badge":badge}), out)?;
        if !self.page_open {
            if !self.sent.contains_key("page") {
                self.send("page",json!({"type":"page","view":{"type":"text","text":" "},"actions":views::page_actions()}),out)?;
            }
            return Ok(());
        }
        let date = now.naive_local();
        let message = self
            .message
            .as_ref()
            .map(|(text, bad)| (text.as_str(), *bad));
        let view = match self.page {
            Page::Home => views::home(
                &self.store,
                status(),
                Home {
                    query: &self.query,
                    category: self.category.as_deref(),
                    shown: self.shown,
                    notice: message,
                    date,
                },
            ),
            Page::Editor => views::editor(
                &self.store,
                Editor {
                    draft: &self.draft,
                    error: self.error.as_deref(),
                    message,
                    confirm_delete: self
                        .confirm
                        .as_deref()
                        .is_some_and(|id| id.starts_with("del:")),
                    date,
                },
            ),
            Page::Categories => views::categories(
                &self.store,
                &self.names,
                self.confirm
                    .as_deref()
                    .and_then(|id| id.strip_prefix("cdel:")),
                &self.new_category,
                message,
            ),
            Page::Settings => views::settings(
                &self.store,
                status(),
                Settings {
                    date_custom: &self.date_custom,
                    time_custom: &self.time_custom,
                    excluded_input: &self.excluded_input,
                    hotkeys_taken: &self.hotkeys_taken,
                    confirmation: self.confirm.as_deref(),
                    message,
                    date,
                    missing_builtins: self.store.missing_builtins(),
                },
            ),
            Page::Import => views::import(
                &self.store,
                &self.import_path,
                self.latest_export.as_ref().map(|entry| entry.1.as_str()),
                self.plan.as_ref().map(|plan| ImportPreview {
                    new: &plan.new,
                    conflicts: &plan.conflicts,
                    new_categories: &plan.new_categories,
                    invalid: plan.invalid,
                    mode: self.import_mode,
                }),
                message,
            ),
            Page::Export => views::export(
                &self.store,
                &self.selected,
                self.last_export.as_ref().and_then(|path| path.to_str()),
                message,
            ),
        };
        self.send(
            "page",
            json!({"type":"page","view":view,"actions":views::page_actions()}),
            out,
        )
    }

    fn send(
        &mut self,
        surface: &'static str,
        value: Value,
        out: &mut impl Write,
    ) -> io::Result<()> {
        if self.sent.get(surface) != Some(&value) {
            emit(out, &value)?;
            self.sent.insert(surface, value);
        }
        Ok(())
    }
}

fn emit(out: &mut impl Write, value: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *out, value)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn main() -> io::Result<()> {
    let data =
        std::env::var_os("FENN_DATA_DIR").map_or_else(|| PathBuf::from(".data"), PathBuf::from);
    let export = std::env::var_os("USERPROFILE")
        .map_or_else(
            || data.clone(),
            |home| PathBuf::from(home).join("Documents"),
        )
        .join("Fenn Text Expander");
    enum Incoming {
        Message(Value),
        Expanded(String),
        Desk(DeskEvent),
        Closed,
    }
    let (inbox, messages) = mpsc::channel();
    let (expansion_events, expansions) = mpsc::channel();
    let input = inbox.clone();
    let desktop_input = inbox.clone();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(message) = serde_json::from_str(&line)
                && input.send(Incoming::Message(message)).is_err()
            {
                return;
            }
        }
        let _ = input.send(Incoming::Closed);
    });
    std::thread::spawn(move || {
        while let Ok(id) = expansions.recv() {
            if inbox.send(Incoming::Expanded(id)).is_err() {
                return;
            }
        }
    });
    let keyboard_enabled = std::env::var_os("FENN_TEST_NO_KEYBOARD").is_none();
    let mut controller = Controller::new(
        Store::load(data)?,
        export,
        expansion_events,
        keyboard_enabled,
    )?;
    if keyboard_enabled {
        let (desk_events, desktop) = mpsc::channel();
        controller.desk = Desk::start(desk_events).ok();
        std::thread::spawn(move || {
            while let Ok(event) = desktop.recv() {
                if desktop_input.send(Incoming::Desk(event)).is_err() {
                    return;
                }
            }
        });
    }
    controller.sync_desk();
    controller.sync_keyboard();
    let mut out = io::stdout().lock();
    controller.draw(&mut out)?;
    loop {
        match messages.recv_timeout(std::time::Duration::from_secs(1)) {
            Ok(Incoming::Message(message)) => match controller.update(&message, &mut out) {
                Ok(false) => break,
                Ok(true) => {}
                Err(error) => emit(
                    &mut out,
                    &json!({"type":"log","level":"error","message":error.to_string()}),
                )?,
            },
            Ok(Incoming::Desk(event)) => controller.desk_event(event, &mut out)?,
            Ok(Incoming::Expanded(id)) => {
                controller
                    .store
                    .record_expansion(&id, chrono::Local::now().timestamp());
                controller.sync_desk();
                controller.draw(&mut out)?;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                controller.store.flush()?;
                controller.draw(&mut out)?;
            }
            Ok(Incoming::Closed) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    controller.desk = None;
    controller.keyboard = None;
    controller.store.flush()
}
