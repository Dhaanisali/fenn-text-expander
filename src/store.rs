use chrono::format::{Item, StrftimeItems};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const CUSTOM: &str = "custom";
const FILES: &[&str] = &["categories", "snippets", "settings", "usage"];
pub const TRIGGERS: &[&str] = &["space", "tab", "enter"];
static UNIQUE: AtomicU64 = AtomicU64::new(0);

pub struct Store {
    directory: PathBuf,
    records: Value,
    dirty: BTreeSet<&'static str>,
}

impl Store {
    pub fn load(directory: impl Into<PathBuf>) -> io::Result<Self> {
        let directory = directory.into();
        let defaults: Value = serde_json::from_str(include_str!("defaults.json"))
            .expect("built-in text expander data must be valid JSON");
        let mut store = Self {
            directory,
            records: defaults.clone(),
            dirty: BTreeSet::new(),
        };
        for &name in FILES {
            let path = store.directory.join(format!("{name}.json"));
            let value: Option<Value> = match fs::read(path) {
                Ok(bytes) => serde_json::from_slice(&bytes).ok(),
                Err(err) if err.kind() == io::ErrorKind::NotFound => None,
                Err(err) => return Err(err),
            };
            match value {
                Some(value) if !value.is_null() => store.records[name] = value,
                _ => {
                    store.dirty.insert(name);
                }
            }
        }
        store.normalize(&defaults);
        Ok(store)
    }

    pub fn get(&self, name: &str) -> &Value {
        &self.records[name]
    }

    pub fn edit(&mut self, name: &'static str) -> Option<&mut Value> {
        if !FILES.contains(&name) {
            return None;
        }
        self.dirty.insert(name);
        self.records.get_mut(name)
    }

    pub fn flush(&mut self) -> io::Result<()> {
        fs::create_dir_all(&self.directory)?;
        while let Some(&name) = self.dirty.first() {
            save_json(
                &self.directory.join(format!("{name}.json")),
                &self.records[name],
            )?;
            self.dirty.remove(name);
        }
        Ok(())
    }

    pub fn active_shortcuts(&self) -> Vec<(String, String)> {
        let enabled: HashSet<_> = items(self.get("categories"))
            .iter()
            .filter(|category| boolean(&category["enabled"], true))
            .filter_map(|category| category["id"].as_str())
            .collect();
        let table: std::collections::HashMap<_, _> = items(self.get("snippets"))
            .iter()
            .filter(|snippet| {
                snippet["enabled"] == true
                    && snippet["text"]
                        .as_str()
                        .is_some_and(|text| !text.is_empty())
                    && snippet["category"]
                        .as_str()
                        .is_some_and(|id| enabled.contains(id))
            })
            .filter_map(|snippet| {
                Some((
                    snippet["shortcut"].as_str()?.to_lowercase(),
                    snippet["id"].as_str()?.to_owned(),
                ))
            })
            .collect();
        table.into_iter().collect()
    }

    fn normalize(&mut self, defaults: &Value) {
        let mut category_ids = HashSet::new();
        let mut categories: Vec<_> = items_or(&self.records["categories"], &defaults["categories"])
            .iter()
            .filter_map(|category| {
                let id = category["id"].as_str()?;
                let name = field(&category["name"], 40);
                if name.is_empty() || !category_ids.insert(id.to_owned()) {
                    return None;
                }
                Some(json!({"id":id,"name":name,"enabled":boolean(&category["enabled"], true)}))
            })
            .collect();
        if category_ids.insert(CUSTOM.to_owned()) {
            categories.push(defaults["categories"][4].clone());
        }
        let mut snippet_ids = HashSet::new();
        let snippets: Vec<_> = items_or(&self.records["snippets"], &defaults["snippets"])
            .iter()
            .filter_map(|snippet| {
                let shortcut: String = field(&snippet["shortcut"], usize::MAX)
                    .chars()
                    .filter(|ch| !ch.is_whitespace())
                    .take(32)
                    .collect();
                if shortcut.is_empty() {
                    return None;
                }
                let id = snippet["id"]
                    .as_str()
                    .map_or_else(|| format!("u:{}", unique_id()), str::to_owned);
                if !snippet_ids.insert(id.clone()) {
                    return None;
                }
                let mut name = field(&snippet["name"], 60);
                if name.is_empty() {
                    name.clone_from(&shortcut);
                }
                let category = snippet["category"]
                    .as_str()
                    .filter(|id| category_ids.contains(*id))
                    .unwrap_or(CUSTOM);
                Some(json!({
                    "id":id,"name":name,"shortcut":shortcut,"category":category,
                    "description":field(&snippet["description"],200),
                    "text":field(&snippet["text"],20000),
                    "enabled":boolean(&snippet["enabled"],true),
                    "pinned":boolean(&snippet["pinned"],false),
                    "builtin":boolean(&snippet["builtin"],false),
                    "personal":boolean(&snippet["personal"],false)
                }))
            })
            .collect();
        let old_usage = &self.records["usage"];
        let by_id = |key: &str| -> serde_json::Map<String, Value> {
            old_usage[key]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(id, value)| snippet_ids.contains(*id) && value.is_number())
                .map(|(id, value)| (id.clone(), value.clone()))
                .collect()
        };
        let recent: Vec<_> = items(&old_usage["recent"])
            .iter()
            .filter_map(Value::as_str)
            .filter(|id| snippet_ids.contains(*id))
            .take(10)
            .collect();
        self.records["usage"] = json!({
            "counts":by_id("counts"),"last":by_id("last"),"recent":recent,
            "total":old_usage["total"].as_i64().unwrap_or(0)
        });
        self.records["settings"] =
            normalize_settings(&self.records["settings"], &defaults["settings"]);
        self.records["categories"] = Value::Array(categories);
        self.records["snippets"] = Value::Array(snippets);
    }
}

fn normalize_settings(saved: &Value, defaults: &Value) -> Value {
    let mut settings = defaults.clone();
    for key in ["enabled", "start_on", "hotkey_search", "hotkey_pause"] {
        if let Some(enabled) = saved[key].as_bool() {
            settings[key] = json!(enabled);
        }
    }
    for key in ["date_format", "time_format"] {
        if let Some(format) = saved[key].as_str().filter(|value| valid_format(value)) {
            settings[key] = json!(format);
        }
    }
    let triggers: Vec<_> = TRIGGERS
        .iter()
        .filter(|trigger| {
            items(&saved["triggers"])
                .iter()
                .any(|value| value.as_str() == Some(**trigger))
        })
        .collect();
    if !triggers.is_empty() {
        settings["triggers"] = json!(triggers);
    }
    let excluded: Vec<String> = items(&saved["excluded"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .take(100)
        .map(|value| value.to_lowercase().chars().take(80).collect())
        .collect();
    settings["excluded"] = json!(excluded);
    settings
}

pub fn valid_format(format: &str) -> bool {
    format.contains('%') && !StrftimeItems::new(format).any(|item| item == Item::Error)
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn items_or<'a>(value: &'a Value, fallback: &'a Value) -> &'a [Value] {
    value
        .as_array()
        .map_or_else(|| items(fallback), Vec::as_slice)
}

fn boolean(value: &Value, default: bool) -> bool {
    value.as_bool().unwrap_or(default)
}

fn field(value: &Value, limit: usize) -> String {
    if let Some(text) = value.as_str() {
        return text.chars().take(limit).collect();
    }
    if value.is_number() {
        return value.to_string().chars().take(limit).collect();
    }
    String::new()
}

fn unique_id() -> String {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{:x}-{:x}-{:x}",
        std::process::id(),
        time,
        UNIQUE.fetch_add(1, Ordering::Relaxed)
    )
}

fn save_json(path: &Path, contents: &Value) -> io::Result<()> {
    let temporary = path.with_extension(format!("{}.tmp", unique_id()));
    let result = (|| {
        let mut writer = BufWriter::new(
            File::options()
                .write(true)
                .create_new(true)
                .open(&temporary)?,
        );
        serde_json::to_writer_pretty(&mut writer, contents)?;
        writer.flush()?;
        writer.get_ref().sync_all()?;
        drop(writer);
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_legacy_json_and_saves_only_edited_records() {
        let directory = std::env::temp_dir().join(format!("fenn-expander-{}", unique_id()));
        fs::create_dir(&directory).unwrap();
        let snippets = r#"[{"id":"u:123","shortcut":" /HeLLo ","text":"Hello","pinned":true,"category":"missing"}]"#;
        fs::write(directory.join("snippets.json"), snippets).unwrap();
        fs::write(
            directory.join("settings.json"),
            r#"{"enabled":false,"triggers":["enter","invalid"],"excluded":["Example.EXE"]}"#,
        )
        .unwrap();
        let mut store = Store::load(&directory).unwrap();
        assert_eq!(store.get("snippets")[0]["category"], "custom");
        assert_eq!(store.get("settings")["enabled"], false);
        assert_eq!(store.get("settings")["triggers"], json!(["enter"]));
        assert_eq!(store.get("settings")["excluded"], json!(["example.exe"]));
        assert_eq!(
            store.active_shortcuts(),
            vec![("/hello".into(), "u:123".into())]
        );

        store.edit("settings").unwrap()["enabled"] = json!(true);
        store.flush().unwrap();
        assert_eq!(
            fs::read_to_string(directory.join("snippets.json")).unwrap(),
            snippets
        );
        assert_eq!(
            Store::load(&directory).unwrap().get("settings")["enabled"],
            true
        );
        fs::remove_dir_all(&directory).unwrap();
    }
}

impl Store {
    pub fn snippet(&self, id: &str) -> Option<&Value> {
        items(self.get("snippets"))
            .iter()
            .find(|entry| entry["id"] == id)
    }

    pub fn search(&self, query: &str, category: Option<&str>) -> Vec<&Value> {
        let mut candidates: Vec<_> = match category {
            Some("recent") => items(&self.get("usage")["recent"])
                .iter()
                .filter_map(|entry| self.snippet(entry.as_str()?))
                .collect(),
            Some("pinned") => items(self.get("snippets"))
                .iter()
                .filter(|entry| entry["pinned"] == true)
                .collect(),
            Some(id) if !id.is_empty() => items(self.get("snippets"))
                .iter()
                .filter(|entry| entry["category"] == id)
                .collect(),
            _ => items(self.get("snippets")).iter().collect(),
        };
        let query = query.trim().to_lowercase();
        if !query.is_empty() {
            candidates.retain(|entry| {
                ["shortcut", "name", "text", "description"]
                    .iter()
                    .any(|key| {
                        entry[*key]
                            .as_str()
                            .is_some_and(|text| text.to_lowercase().contains(&query))
                    })
            });
        }
        if category != Some("recent") {
            candidates.sort_by_cached_key(|entry| {
                (
                    entry["pinned"] != true,
                    field(&entry["shortcut"], 32).to_lowercase(),
                )
            });
        }
        candidates
    }

    pub fn save_snippet(&mut self, draft: &Value, id: Option<&str>) -> Result<String, String> {
        let shortcut = draft["shortcut"].as_str().unwrap_or_default().trim();
        if shortcut.chars().any(char::is_whitespace) {
            return Err("A shortcut can't contain spaces.".into());
        }
        match shortcut.chars().count() {
            0..=1 => {
                return Err("The shortcut needs at least 2 characters, for example /hello.".into());
            }
            33.. => return Err("Keep the shortcut under 33 characters.".into()),
            _ => {}
        }
        let existing = id.and_then(|id| self.snippet(id));
        let lower = shortcut.to_lowercase();
        if let Some(other) = items(self.get("snippets")).iter().find(|entry| {
            entry["id"].as_str() != id
                && entry["shortcut"]
                    .as_str()
                    .is_some_and(|text| text.to_lowercase() == lower)
        }) {
            return Err(format!(
                "{} is already used by “{}”.",
                other["shortcut"].as_str().unwrap_or_default(),
                other["name"].as_str().unwrap_or_default()
            ));
        }
        let text = draft["text"].as_str().unwrap_or_default();
        let personal = existing.is_some_and(|entry| entry["personal"] == true);
        if text.is_empty() && !personal {
            return Err("Add the text to type.".into());
        }
        if text.chars().count() > 20000 {
            return Err("That text is too long.".into());
        }
        let id = existing
            .and_then(|entry| entry["id"].as_str())
            .map_or_else(|| format!("u:{}", unique_id()), str::to_owned);
        let category = draft["category"]
            .as_str()
            .filter(|id| {
                items(self.get("categories"))
                    .iter()
                    .any(|entry| entry["id"] == *id)
            })
            .unwrap_or(CUSTOM);
        let name: String = draft["name"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .chars()
            .take(60)
            .collect();
        let description: String = draft["description"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .chars()
            .take(200)
            .collect();
        let snippet = json!({
            "id":id, "shortcut":shortcut, "name":if name.is_empty() {shortcut} else {&name},
            "text":text, "category":category, "description":description,
            "enabled":boolean(&draft["enabled"],true), "pinned":boolean(&draft["pinned"],false),
            "builtin": existing.is_some_and(|entry| entry["builtin"] == true), "personal":personal
        });
        let snippets = self
            .edit("snippets")
            .and_then(Value::as_array_mut)
            .expect("normalized snippets must be an array");
        if let Some(entry) = snippets.iter_mut().find(|entry| entry["id"] == id) {
            *entry = snippet;
        } else {
            snippets.push(snippet);
        }
        Ok(id)
    }
}

pub fn fill_date_tokens(template: &str, settings: &Value, now: chrono::NaiveDateTime) -> String {
    let date_format = settings["date_format"].as_str().unwrap_or("%d/%m/%Y");
    let time_format = settings["time_format"].as_str().unwrap_or("%I:%M %p");
    let render = |when: chrono::NaiveDateTime, format: &str, fallback: &str| {
        let selected = if valid_format(format) {
            format
        } else {
            fallback
        };
        let result = when.format(selected).to_string();
        if result.is_empty() {
            when.format(fallback).to_string()
        } else {
            result
        }
    };

    let mut result = String::with_capacity(template.len());
    let mut consumed = 0;
    for (start, _) in template.match_indices('{') {
        let tail = &template[start + 1..];
        let Some(end) = tail.find(['{', '}']) else {
            continue;
        };
        if tail.as_bytes()[end] != b'}' {
            continue;
        }
        let token = &tail[..end];
        let (value, format) = token.split_once(':').unwrap_or((token, ""));
        let operator = value.find(['+', '-']).unwrap_or(value.len());
        let (kind, shift) = value.split_at(operator);
        if !matches!(kind, "date" | "time" | "datetime") {
            continue;
        }
        let days = if shift.is_empty() {
            0
        } else {
            let (offset, scale) = shift.strip_suffix('w').map_or((shift, 1), |s| (s, 7));
            if !(2..=5).contains(&offset.len()) || !offset[1..].bytes().all(|b| b.is_ascii_digit())
            {
                continue;
            }
            let Ok(offset) = offset.parse::<i64>() else {
                continue;
            };
            offset * scale
        };
        let Some(when) = now.checked_add_signed(chrono::Duration::days(days)) else {
            continue;
        };
        let replacement = if !format.is_empty() {
            render(when, format, "%d/%m/%Y")
        } else {
            match kind {
                "date" => render(when, date_format, "%d/%m/%Y"),
                "time" => render(when, time_format, "%I:%M %p"),
                _ => format!(
                    "{} {}",
                    render(when, date_format, "%d/%m/%Y"),
                    render(when, time_format, "%I:%M %p")
                ),
            }
        };
        result.push_str(&template[consumed..start]);
        result.push_str(&replacement);
        consumed = start + end + 2;
    }
    result.push_str(&template[consumed..]);
    result
}

#[cfg(test)]
mod date_tests {
    use super::*;

    #[test]
    fn expands_relative_dates_and_preserves_unrecognized_tokens() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 1, 2)
            .unwrap()
            .and_hms_opt(14, 5, 6)
            .unwrap();
        let settings = json!({"date_format":"%Y-%m-%d","time_format":"%H:%M"});
        assert_eq!(
            fill_date_tokens(
                "{datetime} {date+1w} {date-2:%d %b} {date+99999} {ask:Date}",
                &settings,
                now
            ),
            "2026-01-02 14:05 2026-01-09 31 Dec {date+99999} {ask:Date}"
        );
    }
}

impl Store {
    pub fn snippet_flag(&mut self, id: &str, key: &str, value: bool) -> bool {
        if !matches!(key, "enabled" | "pinned") || self.snippet(id).is_none() {
            return false;
        }
        if let Some(entry) = self
            .edit("snippets")
            .and_then(Value::as_array_mut)
            .and_then(|entries| entries.iter_mut().find(|entry| entry["id"] == id))
        {
            entry[key] = json!(value);
            return true;
        }
        false
    }

    pub fn delete_snippet(&mut self, id: &str) -> Option<Value> {
        let index = items(self.get("snippets"))
            .iter()
            .position(|entry| entry["id"] == id)?;
        let snippet = self.edit("snippets")?.as_array_mut()?.remove(index);
        let usage = self.edit("usage")?;
        for key in ["counts", "last"] {
            if let Some(map) = usage[key].as_object_mut() {
                map.remove(id);
            }
        }
        if let Some(recent) = usage["recent"].as_array_mut() {
            recent.retain(|entry| entry != id);
        }
        Some(snippet)
    }

    pub fn record_expansion(&mut self, id: &str, timestamp: i64) {
        if self.snippet(id).is_none() {
            return;
        }
        let usage = self.edit("usage").expect("known usage record");
        let next_count = usage["counts"][id].as_i64().unwrap_or(0).saturating_add(1);
        usage["counts"][id] = json!(next_count);
        usage["last"][id] = json!(timestamp);
        usage["total"] = json!(usage["total"].as_i64().unwrap_or(0).saturating_add(1));
        let recent = usage["recent"]
            .as_array_mut()
            .expect("normalized recent field");
        recent.retain(|entry| entry != id);
        recent.insert(0, json!(id));
        recent.truncate(10);
    }

    pub fn clear_usage(&mut self) {
        if let Some(usage) = self.edit("usage") {
            *usage = json!({"counts":{},"last":{},"recent":[],"total":0});
        }
    }

    pub fn save_category(&mut self, name: &str, id: Option<&str>) -> Result<String, &'static str> {
        let name: String = name.trim().chars().take(40).collect();
        let categories = items(self.get("categories"));
        if name.is_empty()
            || id.is_some_and(|id| !categories.iter().any(|category| category["id"] == id))
        {
            return Err("Enter a name.");
        }
        let lower = name.to_lowercase();
        if categories.iter().any(|category| {
            category["id"].as_str() != id
                && category["name"]
                    .as_str()
                    .is_some_and(|name| name.to_lowercase() == lower)
        }) {
            return Err("There's already a category with that name.");
        }
        let categories = self
            .edit("categories")
            .and_then(Value::as_array_mut)
            .expect("normalized categories array");
        if let Some(category) = categories
            .iter_mut()
            .find(|category| category["id"].as_str() == id)
        {
            category["name"] = json!(name);
            return Ok(category["id"].as_str().unwrap_or_default().to_owned());
        }
        let id = format!("c:{}", unique_id());
        categories.push(json!({"id":id,"name":name,"enabled":true}));
        Ok(id)
    }

    pub fn delete_category(&mut self, id: &str) -> Option<usize> {
        if id == CUSTOM {
            return None;
        }
        let index = items(self.get("categories"))
            .iter()
            .position(|category| category["id"] == id)?;
        self.edit("categories")?.as_array_mut()?.remove(index);
        let mut moved = 0;
        for snippet in self.edit("snippets")?.as_array_mut()? {
            if snippet["category"] == id {
                snippet["category"] = json!(CUSTOM);
                moved += 1;
            }
        }
        Some(moved)
    }

    pub fn export_data(
        &self,
        category_ids: Option<&HashSet<String>>,
        date: chrono::NaiveDateTime,
    ) -> Value {
        let categories: Vec<_> = items(self.get("categories"))
            .iter()
            .filter(|category| {
                category_ids
                    .is_none_or(|ids| category["id"].as_str().is_some_and(|id| ids.contains(id)))
            })
            .collect();
        let names: std::collections::HashMap<_, _> = categories
            .iter()
            .filter_map(|category| Some((category["id"].as_str()?, category["name"].as_str()?)))
            .collect();
        let snippets: Vec<_> = items(self.get("snippets")).iter().filter_map(|snippet| {
            let name = names.get(snippet["category"].as_str()?)?;
            Some(json!({
                "shortcut":snippet["shortcut"],"name":snippet["name"],"text":snippet["text"],
                "category":name,"description":snippet["description"],"enabled":snippet["enabled"],
                "pinned":snippet["pinned"]
            }))
        }).collect();
        let category_names: Vec<_> = categories
            .iter()
            .map(|category| json!({"name":category["name"],"enabled":category["enabled"]}))
            .collect();
        json!({"app":"fenn-text-expander","format":1,"exported":date.format("%Y-%m-%dT%H:%M:%S").to_string(),
            "categories":category_names,"snippets":snippets})
    }
}

#[derive(Clone, Copy)]
pub enum ImportMode {
    Skip,
    Replace,
    Rename,
}

pub struct ImportPlan {
    pub new: Vec<Value>,
    pub conflicts: Vec<Value>,
    pub new_categories: Vec<String>,
    pub invalid: usize,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct ImportResult {
    pub added: usize,
    pub replaced: usize,
    pub skipped: usize,
}

impl Store {
    pub fn by_shortcut(&self, shortcut: &str) -> Option<&Value> {
        let shortcut = shortcut.to_lowercase();
        items(self.get("snippets")).iter().find(|snippet| {
            snippet["shortcut"]
                .as_str()
                .is_some_and(|value| value.to_lowercase() == shortcut)
        })
    }

    pub fn parse_import(&self, raw: &Value) -> Result<ImportPlan, &'static str> {
        let map_entries;
        let entries = if let Some(entries) = raw["snippets"].as_array().or_else(|| raw.as_array()) {
            entries
        } else if let Some(map) = raw
            .as_object()
            .filter(|map| !map.is_empty() && map.values().all(Value::is_string))
        {
            map_entries = map
                .iter()
                .map(|(shortcut, text)| json!({"shortcut":shortcut,"text":text}))
                .collect();
            &map_entries
        } else {
            return Err("This file doesn't look like a snippet export.");
        };
        let have_categories: HashSet<_> = items(self.get("categories"))
            .iter()
            .filter_map(|category| Some(category["name"].as_str()?.to_lowercase()))
            .collect();
        let mut names: Vec<_> = items(&raw["categories"])
            .iter()
            .map(|category| field(&category["name"], 40))
            .filter(|name| !name.is_empty())
            .collect();
        let have_shortcuts: HashSet<_> = items(self.get("snippets"))
            .iter()
            .filter_map(|snippet| Some(snippet["shortcut"].as_str()?.to_lowercase()))
            .collect();
        let mut seen = HashSet::new();
        let mut plan = ImportPlan {
            new: Vec::new(),
            conflicts: Vec::new(),
            new_categories: Vec::new(),
            invalid: 0,
        };
        for entry in entries.iter().take(20000) {
            let shortcut: String = field(&entry["shortcut"], usize::MAX)
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .take(32)
                .collect();
            let text = field(&entry["text"], 20000);
            let lower = shortcut.to_lowercase();
            if shortcut.chars().count() < 2 || text.is_empty() || !seen.insert(lower.clone()) {
                plan.invalid += 1;
                continue;
            }
            let mut name = field(&entry["name"], 60);
            if name.is_empty() {
                name.clone_from(&shortcut);
            }
            let mut category = field(&entry["category"], 40);
            if category.is_empty() {
                category = "My Custom Snippets".into();
            }
            let entry = json!({
                "shortcut":shortcut,"name":name,"text":text,"category":category,
                "description":field(&entry["description"],200),
                "enabled":boolean(&entry["enabled"],true),"pinned":boolean(&entry["pinned"],false)
            });
            if have_shortcuts.contains(&lower) {
                plan.conflicts.push(entry);
            } else {
                plan.new.push(entry);
            }
        }
        for entry in plan.new.iter().chain(&plan.conflicts) {
            let name = entry["category"].as_str().unwrap_or_default();
            if !names.iter().any(|value| value == name) {
                names.push(name.to_owned());
            }
        }
        plan.new_categories = names
            .into_iter()
            .filter(|name| !have_categories.contains(&name.to_lowercase()))
            .collect();
        Ok(plan)
    }

    pub fn apply_import(&mut self, plan: ImportPlan, mode: ImportMode) -> ImportResult {
        for name in &plan.new_categories {
            let _ = self.save_category(name, None);
        }
        let by_name: std::collections::HashMap<_, _> = items(self.get("categories"))
            .iter()
            .filter_map(|category| {
                Some((
                    category["name"].as_str()?.to_lowercase(),
                    category["id"].as_str()?.to_owned(),
                ))
            })
            .collect();
        let mut result = ImportResult::default();
        for (mut entry, from_conflicts) in plan
            .new
            .into_iter()
            .map(|entry| (entry, false))
            .chain(plan.conflicts.into_iter().map(|entry| (entry, true)))
        {
            let shortcut = field(&entry["shortcut"], 32);
            let existing = self
                .by_shortcut(&shortcut)
                .and_then(|entry| entry["id"].as_str())
                .map(str::to_owned);
            let category = field(&entry["category"], 40).to_lowercase();
            entry["category"] = json!(by_name.get(&category).map_or(CUSTOM, String::as_str));
            match (from_conflicts, existing.as_deref(), mode) {
                (false, Some(_), _) | (true, Some(_), ImportMode::Skip) => result.skipped += 1,
                (true, Some(id), ImportMode::Replace) => {
                    if self.save_snippet(&entry, Some(id)).is_ok() {
                        result.replaced += 1;
                    } else {
                        result.skipped += 1;
                    }
                }
                (_, existing, _) => {
                    if existing.is_some() {
                        let base: String = shortcut.chars().take(29).collect();
                        for n in 2.. {
                            let candidate = format!("{base}{n}");
                            if self.by_shortcut(&candidate).is_none() {
                                entry["shortcut"] = json!(candidate);
                                break;
                            }
                        }
                    }
                    if self.save_snippet(&entry, None).is_ok() {
                        result.added += 1;
                    } else {
                        result.skipped += 1;
                    }
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod import_tests {
    use super::*;

    #[test]
    fn previews_and_renames_conflicts_without_overwriting() {
        let mut store = Store::load(std::env::temp_dir().join(unique_id())).unwrap();
        let plan = store
            .parse_import(&json!({"/hello":"New hello","/test":"A test"}))
            .unwrap();
        assert_eq!(plan.conflicts.len(), 1);
        assert_eq!(plan.new.len(), 1);
        assert_eq!(
            store.by_shortcut("/hello").unwrap()["text"],
            "Hello! How are you?"
        );
        assert_eq!(
            store.apply_import(plan, ImportMode::Rename),
            ImportResult {
                added: 2,
                replaced: 0,
                skipped: 0
            }
        );
        assert_eq!(store.by_shortcut("/hello2").unwrap()["text"], "New hello");
        assert_eq!(
            store.by_shortcut("/hello").unwrap()["text"],
            "Hello! How are you?"
        );
    }
}

impl Store {
    pub fn missing_builtins(&self) -> usize {
        let defaults: Value =
            serde_json::from_str(include_str!("defaults.json")).expect("valid built-ins");
        items(&defaults["snippets"])
            .iter()
            .filter(|entry| {
                entry["id"]
                    .as_str()
                    .is_some_and(|id| self.snippet(id).is_none())
            })
            .count()
    }

    fn free_shortcut(&self, shortcut: &str) -> String {
        for number in 2_u64.. {
            let suffix = number.to_string();
            let base: String = shortcut.chars().take(32 - suffix.len()).collect();
            let candidate = format!("{base}{suffix}");
            if self.by_shortcut(&candidate).is_none() {
                return candidate;
            }
        }
        unreachable!("the finite snippet table cannot contain every numeric suffix")
    }

    pub fn duplicate(&mut self, id: &str) -> Option<Value> {
        let entries = items(self.get("snippets"));
        let index = entries.iter().position(|entry| entry["id"] == id)?;
        let mut entry = entries[index].clone();
        entry["id"] = json!(format!("u:{}", unique_id()));
        entry["shortcut"] = json!(self.free_shortcut(entry["shortcut"].as_str()?));
        let name = format!("{} (copy)", entry["name"].as_str().unwrap_or_default());
        entry["name"] = json!(name.chars().take(60).collect::<String>());
        for field in ["builtin", "personal", "pinned"] {
            entry[field] = json!(false);
        }
        self.edit("snippets")?
            .as_array_mut()?
            .insert(index + 1, entry.clone());
        Some(entry)
    }

    pub fn restore_builtins(&mut self, reset: bool) -> usize {
        let defaults: Value =
            serde_json::from_str(include_str!("defaults.json")).expect("valid built-ins");
        let mut changed = 0;
        for original in items(&defaults["snippets"]) {
            let category = original["category"].as_str().unwrap_or_default();
            let categories = items(self.get("categories"));
            if !categories.iter().any(|item| item["id"] == category)
                && let Some(original_category) = items(&defaults["categories"])
                    .iter()
                    .find(|item| item["id"] == category)
            {
                let index = categories.len().saturating_sub(1).min(4);
                self.edit("categories")
                    .and_then(Value::as_array_mut)
                    .expect("categories array")
                    .insert(index, original_category.clone());
            }
            let id = original["id"].as_str().unwrap_or_default();
            let shortcut = original["shortcut"].as_str().unwrap_or_default();
            let index = items(self.get("snippets"))
                .iter()
                .position(|item| item["id"] == id);
            let mut replacement = original.clone();
            match index {
                None => {
                    if self.by_shortcut(shortcut).is_some() {
                        replacement["shortcut"] = json!(self.free_shortcut(shortcut));
                    }
                    self.edit("snippets")
                        .and_then(Value::as_array_mut)
                        .expect("snippets array")
                        .push(replacement);
                    changed += 1;
                }
                Some(index) if reset => {
                    let previous = &self.get("snippets")[index];
                    if original["personal"] == true {
                        replacement["text"] = previous["text"].clone();
                    }
                    if self
                        .by_shortcut(shortcut)
                        .is_some_and(|item| item["id"] != id)
                    {
                        replacement["shortcut"] = previous["shortcut"].clone();
                    }
                    if &replacement != previous {
                        self.edit("snippets").expect("snippets record")[index] = replacement;
                        changed += 1;
                    }
                }
                _ => {}
            }
        }
        changed
    }
}
