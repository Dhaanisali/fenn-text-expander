use crate::store::{Store, fill_date_tokens};
use serde_json::{Value, json};

const GREEN: &str = "#3FB950";
const RED: &str = "#F85149";
const AMBER: &str = "#D29922";
const MUTED: &str = "#8B95A7";

pub enum EngineStatus<'a> {
    Off,
    Starting,
    On,
    Stopped(&'a str),
}

impl EngineStatus<'_> {
    fn appearance(&self) -> (&str, &str, &str) {
        match self {
            Self::Off => ("Off", "dim", MUTED),
            Self::Starting => ("Starting…", AMBER, AMBER),
            Self::On => ("On", GREEN, GREEN),
            Self::Stopped(_) => ("Stopped", RED, RED),
        }
    }
}

pub fn page_actions() -> Value {
    json!([
        {"id":"go:settings","icon":"gear","tooltip":"Settings"},
        {"id":"go:categories","icon":"folders","tooltip":"Categories"},
        {"id":"go:home","icon":"list-bullets","tooltip":"Snippets"}
    ])
}

fn row(children: Vec<Value>, gap: u32) -> Value {
    json!({"type":"row","children":children,"gap":gap,"align":"center"})
}

fn column(children: Vec<Value>, gap: u32) -> Value {
    json!({"type":"column","children":children,"gap":gap})
}

fn spacer() -> Value {
    json!({"type":"spacer"})
}

fn badge(icon: &str, colour: &str, size: u32, filled: bool) -> Value {
    let radius = size as f64 / 2.0;
    let mut glyph = json!({
        "type":"icon","x":radius,"y":radius,"icon":icon,
        "size":(size as f64 * 0.56) as u32,"color":colour
    });
    if filled {
        glyph["fill"] = json!(true);
    }
    json!({"type":"canvas","width":size,"height":size,"shapes":[
        {"type":"circle","x":radius,"y":radius,"r":radius,"fill":format!("{colour}2E")},
        glyph
    ]})
}

fn dim(text: impl Into<String>) -> Value {
    json!({"type":"text","text":text.into(),"size":"small","color":"dim"})
}

fn enabled_toggle(on: bool) -> Value {
    json!({"type":"toggle","id":"enabled","value":on})
}

fn keyboard_keycap(tint: &str, on: bool) -> Value {
    json!({"type":"canvas","width":28,"height":26,"shapes":[
        {"type":"rect","x":1,"y":1,"w":26,"h":24,"radius":7,
            "fill":format!("{tint}22"),"stroke":format!("{tint}66"),"width":1},
        {"type":"icon","x":14,"y":13,"icon":"keyboard","size":16,"color":tint,"fill":on}
    ]})
}

pub fn tile(store: &Store, status: EngineStatus<'_>, width: u32, height: u32, now: f64) -> Value {
    let (state, colour, tint) = status.appearance();
    let on = store.get("settings")["enabled"] == true;
    let count = store.active_shortcuts().len();
    let word = json!({"type":"text","text":state,"bold":true,"color":colour});
    if width >= 240 {
        let usage = store.get("usage");
        let last = usage["recent"][0].as_str().and_then(|id| {
            let shortcut = store.snippet(id)?["shortcut"].as_str()?;
            let ago = elapsed(usage["last"][id].as_f64().unwrap_or(0.0), now);
            Some(format!("Last: {shortcut} · {ago}"))
        });
        return column(
            vec![
                row(
                    vec![
                        badge("keyboard", tint, 34, on),
                        column(
                            vec![
                                json!({"type":"text","text":"Text Expander","bold":true}),
                                word,
                            ],
                            0,
                        ),
                        spacer(),
                        enabled_toggle(on),
                    ],
                    10,
                ),
                dim(last.unwrap_or_else(|| format!("{count} shortcuts ready"))),
            ],
            6,
        );
    }
    if width >= 88 && height >= 88 {
        return column(
            vec![
                row(vec![keyboard_keycap(tint, on), spacer(), word], 6),
                json!({"type":"text","text":"Text Expander","bold":true}),
                row(
                    vec![dim(format!("{count} active")), spacer(), enabled_toggle(on)],
                    6,
                ),
            ],
            6,
        );
    }
    if width >= 88 && height >= 30 {
        let (detail, detail_colour) = if matches!(status, EngineStatus::On) {
            (format!("{count} ready"), "dim")
        } else {
            (state.into(), colour)
        };
        return json!({
            "type":"canvas","width":width.min(130),"height":28,
            "tooltip":format!("Text Expander · {detail}"),
            "shapes":[
                {"type":"rect","x":1,"y":2,"w":26,"h":24,"radius":7,
                    "fill":format!("{tint}22"),"stroke":format!("{tint}66"),"width":1},
                {"type":"icon","x":14,"y":14,"icon":"keyboard","size":16,"color":tint,"fill":on},
                {"type":"text","x":33,"y":8,"text":"Expander","size":11,"color":"text","bold":true},
                {"type":"text","x":33,"y":21,"text":detail,"size":10,"color":detail_colour}
            ]
        });
    }
    row(
        vec![
            badge("keyboard", tint, 30, on),
            column(vec![word, dim(format!("{count} active"))], 0),
            spacer(),
        ],
        8,
    )
}

fn elapsed(timestamp: f64, now: f64) -> String {
    if timestamp == 0.0 {
        return String::new();
    }
    let seconds = (now - timestamp) as i64;
    match seconds {
        ..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86400),
    }
}

fn category_appearance(id: &str) -> (&str, &str, Option<&str>) {
    match id {
        "everyday" => ("chat-circle-text", "#4EA8FF", Some("Everyday")),
        "business" => ("briefcase", "#E3A008", Some("Business")),
        "developer" => ("code", GREEN, Some("Developer")),
        "special" => ("asterisk", "#D66BFF", Some("Symbols")),
        "custom" => ("user", "#FF7A59", Some("Mine")),
        _ => ("folder", MUTED, None),
    }
}

fn truncate(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max {
        return text;
    }
    text.chars().take(max - 1).chain(['…']).collect()
}

fn shortcut_row(
    snippet: &Value,
    active: bool,
    settings: &Value,
    date: chrono::NaiveDateTime,
) -> Value {
    let id = snippet["id"].as_str().unwrap_or_default();
    let shortcut = snippet["shortcut"].as_str().unwrap_or_default();
    let enabled = snippet["enabled"] == true;
    let pinned = snippet["pinned"] == true;
    let text = snippet["text"].as_str().unwrap_or_default();
    let (preview, preview_colour) = if snippet["personal"] == true && text.is_empty() {
        ("Not set yet · click the pencil to add yours".into(), AMBER)
    } else {
        let text = fill_date_tokens(text, settings, date).replace("{cursor}", "|");
        let prefix = if !enabled {
            "Off · "
        } else if !active {
            "Category off · "
        } else {
            ""
        };
        (
            truncate(&format!("{prefix}{text}"), 52),
            if active { "text" } else { "dim" },
        )
    };
    let (icon, colour, _) = category_appearance(snippet["category"].as_str().unwrap_or_default());
    let pin_colour = if pinned { "accent" } else { "faint" };
    let mut pin =
        json!({"type":"icon","x":14,"y":14,"icon":"push-pin","size":15,"color":pin_colour});
    if pinned {
        pin["fill"] = json!(true);
    }
    let pin_button = json!({"type":"canvas","width":28,"height":28,"id":format!("pin:{id}"),
        "tooltip":if pinned {"Pinned · click to unpin"} else {"Pin to the top"},
        "shapes":[{"type":"circle","x":14,"y":14,"r":14,"fill":"#FFFFFF10"},pin]});
    json!({"type":"card","padding":10,"children":[row(vec![
        badge(icon, if active {colour} else {MUTED}, 32, false),
        column(vec![
            json!({"type":"text","text":shortcut,"color":if active {"accent"} else {"dim"},"mono":true,"bold":true}),
            json!({"type":"text","text":preview,"color":preview_colour,"size":"small"}),
        ], 2),
        spacer(), pin_button,
        json!({"type":"toggle","id":format!("on:{id}"),"tooltip":"Expand this snippet","value":enabled}),
        json!({"type":"button","id":format!("edit:{id}"),"icon":"pencil-simple","tooltip":"Edit or delete"}),
    ], 12)]})
}

fn group(icon: &str, color: &str, title: &str, count: usize) -> Value {
    row(
        vec![
            json!({"type":"icon","size":14,"icon":icon,"color":color,"fill":true}),
            json!({"type":"text","size":"small","bold":true,"color":"dim","text":title}),
            json!({"type":"text","size":"small","color":"faint","text":count.to_string()}),
            spacer(),
        ],
        6,
    )
}

pub struct Home<'a> {
    pub query: &'a str,
    pub category: Option<&'a str>,
    pub shown: usize,
    pub notice: Option<(&'a str, bool)>,
    pub date: chrono::NaiveDateTime,
}

pub fn home(store: &Store, status: EngineStatus<'_>, state: Home<'_>) -> Value {
    let settings = store.get("settings");
    let on = settings["enabled"] == true;
    let (word, colour, tint) = status.appearance();
    let active: std::collections::HashSet<_> = store
        .active_shortcuts()
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    let triggers = [("space", "Space"), ("tab", "Tab"), ("enter", "Enter")]
        .into_iter()
        .filter_map(|(id, label)| {
            settings["triggers"]
                .as_array()?
                .iter()
                .any(|value| value == id)
                .then_some(label)
        })
        .collect::<Vec<_>>()
        .join(" or ");
    let heading = if colour == RED {
        "Text expansion stopped".into()
    } else {
        format!("Text expansion is {}", word.to_lowercase())
    };
    let hint = match status {
        EngineStatus::Stopped(error) => error.to_owned(),
        _ if on => format!(
            "Type a shortcut, then press {triggers}. {} ready.",
            active.len()
        ),
        _ => "Turn on to expand shortcuts in any app.".into(),
    };
    let mut toggle = enabled_toggle(on);
    toggle["tooltip"] = json!("Turn text expansion on or off");
    let cats = store
        .get("categories")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let mut labels = vec!["All".to_owned(), "Pinned".to_owned(), "Recent".to_owned()];
    let mut keys = vec![None, Some("pinned"), Some("recent")];
    for cat in cats {
        let id = cat["id"].as_str().unwrap_or_default();
        keys.push(Some(id));
        labels.push(chip_name(cat));
    }
    let sel = keys
        .iter()
        .position(|key| *key == state.category)
        .unwrap_or(0);
    let mut top = vec![
        row(
            vec![
                json!({"type":"input","id":"q","value":state.query,"hint":"Search shortcuts, names or text","width":446,"live":true}),
                spacer(),
                json!({"type":"button","id":"new","label":"New","icon":"plus","primary":true}),
            ],
            8,
        ),
        json!({"type":"card","padding":12,"children":[row(vec![
            badge("keyboard", tint, 38, on),
            column(vec![
                json!({"type":"text","text":heading,"bold":true,"color":if colour=="dim" {"text"} else {colour}}),
                json!({"type":"text","text":hint,"color":"dim","size":"small","wrap":true}),
            ], 0),
            spacer(), toggle,
        ], 12)]}),
        json!({"type":"chips","id":"cat","options":labels,"selected":sel}),
    ];
    if let Some((text, bad)) = state.notice {
        let (icon, colour) = if bad {
            ("warning-circle", RED)
        } else {
            ("check-circle", GREEN)
        };
        top.push(json!({"type":"card","padding":8,"children":[row(vec![
            json!({"type":"icon","size":16,"icon":icon,"color":colour,"fill":true}),
            json!({"type":"text","text":text,"size":"small","color":colour,"wrap":true}),
            spacer()
        ], 8)]}));
    }
    let found = store.search(state.query, state.category);
    let render = |entry: &&Value| {
        shortcut_row(
            entry,
            entry["id"].as_str().is_some_and(|id| active.contains(id)),
            settings,
            state.date,
        )
    };
    let mut rows = Vec::new();
    let shown = &found[..found.len().min(state.shown)];
    if found.is_empty() {
        let (icon, title, sub) = match state.category {
            _ if !state.query.is_empty() => (
                "magnifying-glass",
                "No matches",
                format!("Nothing has “{}” in it.", truncate(state.query, 30)),
            ),
            Some("recent") => (
                "clock-counter-clockwise",
                "Nothing yet",
                "Snippets you expand show up here.".into(),
            ),
            Some("pinned") => (
                "push-pin",
                "No pinned snippets",
                "Pin the ones you use most and they stay on top.".into(),
            ),
            _ => (
                "note-blank",
                "No snippets here",
                "Click New to add one.".into(),
            ),
        };
        rows.push(json!({"type":"card","padding":12,"children":[{"type":"column","gap":6,"align":"center","children":[
            {"type":"spacer","size":6},{"type":"icon","size":32,"icon":icon,"color":"faint"},
            {"type":"text","text":title,"bold":true},{"type":"text","text":sub,"size":"small","color":"dim","wrap":true},{"type":"spacer","size":6}
        ]}]}));
    } else if state.category.is_none() && state.query.is_empty() {
        let pinned: Vec<_> = shown
            .iter()
            .filter(|entry| entry["pinned"] == true)
            .collect();
        if !pinned.is_empty() {
            rows.push(group("push-pin", "#D66BFF", "Pinned", pinned.len()));
            rows.extend(pinned.into_iter().map(render));
        }
        for cat in cats {
            let id = cat["id"].as_str().unwrap_or_default();
            let in_category = |entry: &&Value| entry["category"] == id && entry["pinned"] != true;
            let entries: Vec<_> = shown.iter().filter(|entry| in_category(entry)).collect();
            if !entries.is_empty() {
                let (icon, colour, _) = category_appearance(id);
                rows.push(group(
                    icon,
                    colour,
                    cat["name"].as_str().unwrap_or_default(),
                    found.iter().copied().filter(in_category).count(),
                ));
                rows.extend(entries.into_iter().map(render));
            }
        }
    } else {
        rows.extend(shown.iter().map(render));
    }
    if found.len() > shown.len() {
        rows.push(json!({"type":"button","id":"more","label":format!("Show more ({} left)",found.len()-shown.len()),"icon":"caret-down","width":0}));
    }
    rows.push(json!({"type":"spacer","size":4}));
    top.push(json!({"type":"column","children":rows,"gap":6,"scroll":true,"id":format!("list:{}", state.category.unwrap_or("None"))}));
    column(top, 10)
}

fn scroll(children: Vec<Value>, gap: u32, id: &str) -> Value {
    json!({"type":"column","children":children,"gap":gap,"scroll":true,"id":id})
}

fn line(mut children: Vec<Value>, gap: u32) -> Value {
    children.push(spacer());
    row(children, gap)
}

fn label(text: &str) -> Value {
    json!({"type":"text","text":text,"size":"small","color":"dim","wrap":true})
}

fn input(id: &str, value: &str, width: u32, hint: Option<&str>) -> Value {
    let mut node = json!({"type":"input","id":id,"value":value,"width":width,"live":true});
    if let Some(hint) = hint {
        node["hint"] = json!(hint);
    }
    node
}

fn card(children: Vec<Value>, padding: u32, gap: u32) -> Value {
    json!({"type":"card","children":children,"padding":padding,"gap":gap})
}

fn grid(columns: u32, children: Vec<Value>, gap: u32) -> Value {
    json!({"type":"grid","columns":columns,"children":children,"gap":gap})
}

fn section(icon: &str, colour: &str, title: &str, subtitle: Option<&str>) -> Value {
    let mut words = vec![json!({"type":"text","text":title,"bold":true})];
    words.extend(subtitle.map(label));
    line(vec![badge(icon, colour, 28, false), column(words, 0)], 10)
}

fn notice(text: &str, bad: bool) -> Value {
    let (icon, color) = if bad {
        ("warning-circle", RED)
    } else {
        ("check-circle", GREEN)
    };
    json!({"type":"card","padding":8,"children":[line(vec![
        json!({"type":"icon","icon":icon,"size":16,"color":color,"fill":true}),
        json!({"type":"text","text":text,"size":"small","color":color,"wrap":true})
    ],8)]})
}

fn confirm(title: &str, subtitle: &str, action: &str, cancel: &str) -> Value {
    card(
        vec![
            line(
                vec![
                    json!({"type":"icon","icon":"warning","size":18,"color":AMBER}),
                    json!({"type":"text","text":title,"bold":true}),
                ],
                8,
            ),
            label(subtitle),
            grid(
                2,
                vec![
                    json!({"type":"button","id":cancel,"label":"Keep","primary":true,"width":0}),
                    json!({"type":"button","id":action,"label":"Delete","width":0}),
                ],
                6,
            ),
        ],
        12,
        8,
    )
}

pub fn categories(
    store: &Store,
    names: &std::collections::HashMap<String, String>,
    delete_id: Option<&str>,
    new_name: &str,
    message: Option<(&str, bool)>,
) -> Value {
    let mut counts = std::collections::HashMap::new();
    for snippet in store.search("", None) {
        if let Some(id) = snippet["category"].as_str() {
            *counts.entry(id).or_insert(0) += 1;
        }
    }
    let mut rows = vec![line(
        vec![
            badge("folders", MUTED, 34, false),
            column(
                vec![
                    json!({"type":"text","text":"Categories","size":"title","bold":true}),
                    label("Turn a whole group on or off, rename it, or add your own."),
                ],
                0,
            ),
        ],
        10,
    )];
    rows.extend(message.map(|(text, bad)| notice(text, bad)));
    for category in store.get("categories").as_array().into_iter().flatten() {
        let id = category["id"].as_str().unwrap_or_default();
        let saved_name = category["name"].as_str().unwrap_or_default();
        let count = counts.get(id).copied().unwrap_or(0);
        if Some(id) == delete_id {
            rows.push(confirm(
                &format!("Delete “{saved_name}”?"),
                &format!("Its {count} snippets move to My Custom Snippets."),
                &format!("cdelyes:{id}"),
                "cdelno",
            ));
            continue;
        }
        let name = names.get(id).map_or(saved_name, String::as_str);
        let enabled = category["enabled"] == true;
        let (icon, colour, _) = category_appearance(id);
        let delete = if id == "custom" {
            json!({"type":"canvas","width":28,"height":28,"shapes":[]})
        } else {
            json!({"type":"button","id":format!("cdel:{id}"),"icon":"trash","tooltip":"Delete category"})
        };
        let mut body = vec![row(
            vec![
                badge(icon, if enabled { colour } else { MUTED }, 32, false),
                column(
                    vec![
                        input(&format!("cname:{id}"), name, 266, None),
                        json!({"type":"text","size":"small","color":"faint","text":format!("{count} snippets{}",if enabled {""} else {" · off"})}),
                    ],
                    2,
                ),
                spacer(),
                json!({"type":"toggle","id":format!("cen:{id}"),"value":enabled,"tooltip":"Expand this category's snippets"}),
                delete,
                json!({"type":"button","id":format!("cview:{id}"),"icon":"arrow-right","tooltip":"Show its snippets"}),
            ],
            8,
        )];
        if name != saved_name {
            body.push(grid(2, vec![
                json!({"type":"button","id":format!("cren:{id}"),"label":"Rename","icon":"check","primary":true,"width":0}),
                json!({"type":"button","id":format!("cundo:{id}"),"label":"Cancel","width":0}),
            ], 6));
        }
        rows.push(card(body, 10, 8));
    }
    rows.push(card(vec![
        section("folder-plus", GREEN, "New category", None),
        row(vec![
            input("cnew", new_name, 426, Some("For example: Support replies")),
            spacer(),
            json!({"type":"button","id":"cadd","label":"Add","icon":"plus","primary":true,"width":86}),
        ], 8),
    ], 12, 8));
    rows.push(label("Deleting a category moves its snippets to My Custom Snippets. To move one snippet, edit it and pick another category."));
    rows.push(json!({"type":"spacer","size":6}));
    scroll(rows, 8, "categories")
}

pub struct Editor<'a> {
    pub draft: &'a Value,
    pub error: Option<&'a str>,
    pub message: Option<(&'a str, bool)>,
    pub confirm_delete: bool,
    pub date: chrono::NaiveDateTime,
}

pub fn editor(store: &Store, state: Editor<'_>) -> Value {
    let draft = state.draft;
    let field = |key: &str| draft[key].as_str().unwrap_or_default();
    let id = draft["id"].as_str();
    let shortcut = field("shortcut");
    let category = field("category");
    let title = if id.is_none() {
        "New snippet".to_owned()
    } else {
        format!(
            "Edit {}",
            if shortcut.is_empty() {
                "snippet"
            } else {
                shortcut
            }
        )
    };
    let mut fixed = vec![row(
        vec![
            badge("pencil-simple", category_appearance(category).1, 30, false),
            json!({"type":"text","text":truncate(&title,28),"size":"title","bold":true}),
            spacer(),
            json!({"type":"button","id":"cancel","label":"Cancel","width":90}),
            json!({"type":"button","id":"save","label":"Save","icon":"check","primary":true,"width":90}),
        ],
        8,
    )];
    fixed.extend(state.error.map(|text| notice(text, true)));
    fixed.extend(state.message.map(|(text, bad)| notice(text, bad)));
    if let Some(id) = id.filter(|_| state.confirm_delete) {
        let hint = if store
            .snippet(id)
            .is_some_and(|entry| entry["builtin"] == true)
        {
            "You can restore it in Settings."
        } else {
            "This can't be undone."
        };
        fixed.push(confirm(
            &format!("Delete {shortcut}?"),
            hint,
            &format!("delyes:{id}"),
            "delno",
        ));
    }
    let settings = store.get("settings");
    let triggers = [("space", "Space"), ("tab", "Tab"), ("enter", "Enter")]
        .into_iter()
        .filter_map(|(id, label)| {
            settings["triggers"]
                .as_array()?
                .iter()
                .any(|value| value == id)
                .then_some(label)
        })
        .collect::<Vec<_>>()
        .join(" or ");
    let hint = format!("What you type, then {triggers}. No spaces in it.");
    let mut body = vec![card(
        vec![
            section("lightning", "#4EA8FF", "Shortcut", Some(&hint)),
            grid(
                2,
                vec![
                    column(
                        vec![
                            label("Shortcut"),
                            input("f:shortcut", shortcut, 254, Some("/hello")),
                        ],
                        4,
                    ),
                    column(
                        vec![
                            label("Name"),
                            input("f:name", field("name"), 254, Some("Greeting")),
                        ],
                        4,
                    ),
                ],
                12,
            ),
        ],
        12,
        10,
    )];
    let lines: Vec<&str> = draft["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut controls = vec![section(
        "text-align-left",
        GREEN,
        "Text",
        Some("Press Enter in a line to start the next one."),
    )];
    for (index, value) in lines.iter().enumerate() {
        let multiple = lines.len() > 1;
        let mut parts = vec![input(
            &format!("ln:{index}"),
            value,
            if multiple { 472 } else { 516 },
            Some(if index == 0 {
                "Text to type"
            } else {
                "Next line"
            }),
        )];
        if multiple {
            parts.push(json!({"type":"button","id":format!("lndel:{index}"),"icon":"x","tooltip":"Remove this line"}));
        }
        controls.push(line(parts, 6));
    }
    let mut buttons =
        vec![json!({"type":"button","id":"lnadd","label":"Line","icon":"plus","width":0})];
    for (id, title, icon, tip) in [
        ("date", "Date", "calendar-blank", "Today's date, when typed"),
        ("time", "Time", "clock", "The time, when typed"),
        ("datetime", "Both", "calendar-dots", "Date and time"),
        (
            "cursor",
            "Cursor",
            "cursor-text",
            "Where the cursor lands after the text is typed",
        ),
        (
            "clipboard",
            "Clipboard",
            "clipboard-text",
            "Whatever you copied last, when typed",
        ),
        (
            "ask",
            "Fill-in",
            "textbox",
            "Asks you for it each time. Change Name to what you want asked",
        ),
    ] {
        buttons.push(json!({"type":"button","id":format!("tok:{id}"),"label":title,"icon":icon,"tooltip":tip,"width":0}));
    }
    controls.push(grid(4, buttons, 6));
    body.push(card(controls, 12, 8));

    let text = lines.join("\n");
    if !text.trim().is_empty() {
        let preview = fill_date_tokens(&text, settings, state.date).replace("{cursor}", "|");
        if !preview.is_empty() {
            body.push(card(vec![
                line(vec![json!({"type":"icon","icon":"eye","size":16,"color":"accent"}),
                    json!({"type":"text","text":"Preview","size":"small","bold":true,"color":"dim"})],6),
                json!({"type":"text","text":preview,"wrap":true}),
            ],12,6));
        }
    }
    let cats = store
        .get("categories")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let index = cats
        .iter()
        .position(|entry| entry["id"] == category)
        .unwrap_or_else(|| cats.len().saturating_sub(1));
    let labels: Vec<_> = cats.iter().map(chip_name).collect();
    body.push(card(vec![
        section("folder", AMBER, "Details", None),
        label("Category"),
        json!({"type":"chips","id":"dcat","options":labels,"selected":index}),
        label("Description (optional)"),
        input("f:description",field("description"),532,Some("What it's for")),
        grid(2,vec![
            json!({"type":"toggle","id":"f:enabled","value":draft["enabled"] == true,"label":"Enabled"}),
            json!({"type":"toggle","id":"f:pinned","value":draft["pinned"] == true,"label":"Pinned"}),
        ],8),
    ],12,8));
    if let Some(id) = id.filter(|_| !state.confirm_delete) {
        body.push(grid(2,vec![
            json!({"type":"button","id":"dup","label":"Duplicate","icon":"copy","width":0}),
            json!({"type":"button","id":format!("del:{id}"),"label":"Delete","icon":"trash","width":0}),
        ],6));
    }
    body.push(json!({"type":"spacer","size":6}));
    fixed.push(scroll(body, 10, &format!("edit:{}", id.unwrap_or("new"))));
    column(fixed, 10)
}

fn chip_name(category: &Value) -> String {
    let name = category["name"].as_str().unwrap_or_default();
    match (category["id"].as_str().unwrap_or_default(), name) {
        ("everyday", "Everyday Communication") => "Everyday".into(),
        ("business", "Business & Professional") => "Business".into(),
        ("developer", "Developer") => "Developer".into(),
        ("special", "Special Characters") => "Symbols".into(),
        ("custom", "My Custom Snippets") => "Mine".into(),
        _ => truncate(name, 14),
    }
}

const DATE_FORMATS: &[&str] = &["%d/%m/%Y", "%m/%d/%Y", "%Y-%m-%d", "%d %b %Y", "%b %d, %Y"];
const TIME_FORMATS: &[&str] = &["%I:%M %p", "%H:%M", "%I:%M:%S %p", "%H:%M:%S"];

fn page_title(icon: &str, title: &str, subtitle: &str) -> Value {
    line(
        vec![
            badge(icon, MUTED, 34, false),
            column(
                vec![
                    json!({"type":"text","size":"title","bold":true,"text":title}),
                    label(subtitle),
                ],
                0,
            ),
        ],
        10,
    )
}

fn setting_row(title: &str, subtitle: &str, control: Value) -> Value {
    row(
        vec![
            column(
                vec![json!({"type":"text","text":title}), label(subtitle)],
                0,
            ),
            spacer(),
            control,
        ],
        10,
    )
}

fn button(id: &str, title: &str, icon: Option<&str>, width: u32, primary: Option<bool>) -> Value {
    let mut value = json!({"type":"button","id":id,"label":title,"width":width});
    if let Some(icon) = icon {
        value["icon"] = json!(icon);
    }
    if let Some(primary) = primary {
        value["primary"] = json!(primary);
    }
    value
}

pub struct Settings<'a> {
    pub date_custom: &'a str,
    pub time_custom: &'a str,
    pub excluded_input: &'a str,
    pub hotkeys_taken: &'a [String],
    pub confirmation: Option<&'a str>,
    pub message: Option<(&'a str, bool)>,
    pub date: chrono::NaiveDateTime,
    pub missing_builtins: usize,
}

pub fn settings(store: &Store, status: EngineStatus<'_>, state: Settings<'_>) -> Value {
    let cfg = store.get("settings");
    let toggle = |id: &str, key: &str| json!({"type":"toggle","id":id,"value":cfg[key] == true});
    let on = cfg["enabled"] == true;
    let mut rows = vec![page_title(
        "gear",
        "Settings",
        "Everything stays on this PC.",
    )];
    rows.extend(state.message.map(|(text, bad)| notice(text, bad)));
    let word = match status {
        EngineStatus::On => "On · listening for shortcuts",
        EngineStatus::Stopped(error) => error,
        EngineStatus::Off => "Off",
        EngineStatus::Starting => "Starting…",
    };
    let mut header = section(
        "power",
        if on { GREEN } else { MUTED },
        "Text expansion",
        Some(word),
    );
    header["children"]
        .as_array_mut()
        .unwrap()
        .push(toggle("enabled", "enabled"));
    rows.push(card(
        vec![
            header,
            json!({"type":"divider"}),
            setting_row(
                "Turn on when Fenn starts",
                "Off: it starts switched off each time.",
                toggle("start_on", "start_on"),
            ),
        ],
        12,
        10,
    ));
    let triggers = [("space","Space"),("tab","Tab"),("enter","Enter")].into_iter().map(|(id,name)| {
        let value = cfg["triggers"].as_array().is_some_and(|triggers| triggers.iter().any(|value| value==id));
        json!({"type":"card","padding":8,"children":[{"type":"toggle","id":format!("trig:{id}"),"label":name,"value":value}]})
    }).collect();
    rows.push(card(vec![
        section("keyboard","#4EA8FF","Expand when I press",Some("Space types a space after the text.")),
        grid(3,triggers,8),
        label("Tab and Enter expand without being sent, so Enter won't post a chat message by accident."),
    ],12,10));
    let example = chrono::NaiveDate::from_ymd_opt(2026, 12, 4)
        .unwrap()
        .and_hms_opt(14, 30, 5)
        .unwrap();
    let mut formats = Vec::new();
    for (kind, title, icon, id, presets, custom, hint) in [
        (
            "date",
            "Date format",
            "calendar-blank",
            "df",
            DATE_FORMATS,
            state.date_custom,
            "Your own, e.g. %d.%m.%Y",
        ),
        (
            "time",
            "Time format",
            "clock",
            "tf",
            TIME_FORMATS,
            state.time_custom,
            "Your own, e.g. %H.%M",
        ),
    ] {
        let token = format!("{{{kind}}}");
        let preview = fill_date_tokens(&token, cfg, state.date);
        let labels: Vec<_> = presets
            .iter()
            .map(|format| example.format(format).to_string())
            .chain(["Custom".into()])
            .collect();
        let selected = presets
            .iter()
            .position(|format| cfg[format!("{kind}_format")] == *format)
            .unwrap_or(presets.len());
        formats.push(section(
            icon,
            AMBER,
            title,
            Some(&format!("/{kind} and {token} type {preview}")),
        ));
        formats.push(json!({"type":"chips","id":id,"options":labels,"selected":selected}));
        formats.push(row(
            vec![
                input(&format!("{id}c"), custom, 426, Some(hint)),
                spacer(),
                button(&format!("{id}set"), "Use", None, 86, None),
            ],
            8,
        ));
        if kind == "date" {
            formats.push(json!({"type":"divider"}));
        }
    }
    formats.push(label("%d day · %m month · %b month name · %Y year · %H hour (24h) · %I hour (12h) · %M minutes · %p AM/PM. A snippet can use its own: {date:%Y}, or count ahead: {date+7}, {date+2w}."));
    rows.push(card(formats, 12, 10));
    let mut hotkeys = vec![
        section(
            "command",
            "#4EA8FF",
            "Hotkeys",
            Some("These work in any app, even while expansion is off."),
        ),
        setting_row(
            "Quick search · Ctrl+Alt+Shift+F",
            "Find a snippet and type it where you are.",
            toggle("hotkey:search", "hotkey_search"),
        ),
        setting_row(
            "Pause or resume · Ctrl+Alt+Shift+P",
            "A pause mark shows on the notch.",
            toggle("hotkey:pause", "hotkey_pause"),
        ),
    ];
    if !state.hotkeys_taken.is_empty() {
        hotkeys.push(json!({"type":"text","text":format!("Another program already uses {}.",state.hotkeys_taken.join(", ")),"size":"small","color":RED,"wrap":true}));
    }
    rows.push(card(hotkeys, 12, 10));
    let mut excluded = vec![section(
        "prohibit",
        RED,
        "Never expand in",
        Some(
            "Password fields, sign-in and UAC prompts, admin windows, Fenn and password managers are always skipped.",
        ),
    )];
    for (index, name) in cfg["excluded"].as_array().into_iter().flatten().enumerate() {
        excluded.push(json!({"type":"card","padding":6,"children":[line(vec![
            json!({"type":"icon","icon":"app-window","size":16,"color":"dim"}),
            json!({"type":"text","text":name,"mono":true}),spacer(),
            json!({"type":"button","id":format!("exdel:{index}"),"icon":"x","tooltip":"Remove"}),
        ],8)]}));
    }
    excluded.push(row(
        vec![
            input(
                "exin",
                state.excluded_input,
                426,
                Some("Program file, e.g. code.exe"),
            ),
            spacer(),
            button("exadd", "Add", Some("plus"), 86, None),
        ],
        8,
    ));
    rows.push(card(excluded, 12, 8));
    let restore = if state.missing_builtins == 0 {
        "Built-ins complete".into()
    } else {
        format!("Restore {} deleted", state.missing_builtins)
    };
    let mut snippets = vec![
        section(
            "stack",
            "#D66BFF",
            "Snippets",
            Some("Back up, move to another PC, or undo changes to the built-ins."),
        ),
        grid(
            2,
            vec![
                button("go:import", "Import", Some("download-simple"), 0, None),
                button("go:export", "Export", Some("upload-simple"), 0, None),
            ],
            6,
        ),
        grid(
            2,
            vec![
                button(
                    "restore",
                    &restore,
                    Some("arrow-counter-clockwise"),
                    0,
                    None,
                ),
                button(
                    "reset",
                    "Reset built-ins",
                    Some("arrows-counter-clockwise"),
                    0,
                    None,
                ),
            ],
            6,
        ),
    ];
    if state.confirmation == Some("reset") {
        let mut dialog = confirm(
            "Reset every built-in snippet?",
            "Your own snippets and the details you filled in (/email, /phone, /address, /sign) are kept.",
            "resetyes",
            "resetno",
        );
        dialog["children"][2]["children"][0]["label"] = json!("Cancel");
        dialog["children"][2]["children"][1]["label"] = json!("Reset");
        snippets.push(dialog);
    }
    rows.push(card(snippets, 12, 8));
    let total = store.get("usage")["total"].as_i64().unwrap_or(0);
    let mut usage = vec![
        section(
            "chart-line-up",
            AMBER,
            "Usage history",
            Some(&format!(
                "{total} expansions counted. Only counts are kept, never what you type."
            )),
        ),
        button("clear", "Clear usage history", Some("broom"), 0, None),
    ];
    if state.confirmation == Some("clear") {
        let mut dialog = confirm(
            "Clear the usage history?",
            "Counts and the Recent list start again from zero.",
            "clearyes",
            "clearno",
        );
        dialog["children"][2]["children"][0]["label"] = json!("Cancel");
        dialog["children"][2]["children"][1]["label"] = json!("Clear");
        usage.push(dialog);
    }
    rows.push(card(usage, 12, 8));
    rows.push(card(vec![
        section("shield-check",GREEN,"Privacy",None),
        label("Keys are checked on this PC as you type and forgotten straight away: only the last few characters are held in memory to spot a shortcut. Nothing is logged, saved or sent anywhere, and the keyboard listener runs only while expansion is on."),
    ],12,8));
    rows.push(json!({"type":"spacer","size":6}));
    scroll(rows, 10, "settings")
}

pub fn export(
    store: &Store,
    selected: &std::collections::HashSet<String>,
    saved: Option<&str>,
    message: Option<(&str, bool)>,
) -> Value {
    let all = store.search("", None);
    let mut picked = 0;
    let mut rows = vec![page_title(
        "upload-simple",
        "Export snippets",
        "A JSON file for a backup or another PC.",
    )];
    rows.extend(message.map(|(text, bad)| notice(text, bad)));
    let mut choices = vec![section(
        "check-square",
        "#4EA8FF",
        "Pick categories",
        Some("Or export everything."),
    )];
    for category in store.get("categories").as_array().into_iter().flatten() {
        let id = category["id"].as_str().unwrap_or_default();
        let (icon, color, _) = category_appearance(id);
        let count = all
            .iter()
            .filter(|snippet| snippet["category"] == id)
            .count();
        let checked = selected.contains(id);
        if checked {
            picked += count;
        }
        choices.push(row(
            vec![
                badge(icon, color, 26, false),
                json!({"type":"text","text":category["name"]}),
                json!({"type":"text","text":count.to_string(),"size":"small","color":"faint"}),
                spacer(),
                json!({"type":"toggle","id":format!("xsel:{id}"),"value":checked}),
            ],
            10,
        ));
    }
    rows.push(card(choices, 12, 8));
    rows.push(grid(
        2,
        vec![
            button(
                "xall",
                &format!("Export all ({})", all.len()),
                Some("upload-simple"),
                0,
                Some(true),
            ),
            button(
                "xsel",
                &format!("Export selected ({picked})"),
                None,
                0,
                None,
            ),
        ],
        6,
    ));
    if let Some(path) = saved {
        rows.push(card(
            vec![
                section("file-text", GREEN, "Saved", Some(&truncate(path, 80))),
                button("xopen", "Open folder", Some("folder-open"), 0, None),
            ],
            12,
            8,
        ));
    }
    rows.push(json!({"type":"spacer","size":6}));
    scroll(rows, 10, "export")
}

use crate::store::ImportMode;

pub struct ImportPreview<'a> {
    pub new: &'a [Value],
    pub conflicts: &'a [Value],
    pub new_categories: &'a [String],
    pub invalid: usize,
    pub mode: ImportMode,
}

pub fn import(
    store: &Store,
    path: &str,
    latest: Option<&str>,
    preview: Option<ImportPreview<'_>>,
    message: Option<(&str, bool)>,
) -> Value {
    let mut rows = vec![page_title(
        "download-simple",
        "Import snippets",
        "You see a preview first. Nothing changes until you confirm.",
    )];
    rows.extend(message.map(|(text, bad)| notice(text, bad)));
    let mut source = vec![
        section(
            "file-arrow-down",
            "#4EA8FF",
            "File",
            Some("Paste the full path of a .json export."),
        ),
        row(
            vec![
                input(
                    "ipath",
                    path,
                    426,
                    Some(r"C:\Users\you\Documents\snippets.json"),
                ),
                spacer(),
                button("ipreview", "Preview", None, 86, Some(true)),
            ],
            8,
        ),
    ];
    if let Some(latest) = latest {
        source.push(button(
            "ilatest",
            &format!("Use my latest export ({latest})"),
            Some("clock-counter-clockwise"),
            0,
            None,
        ));
    }
    rows.push(card(source, 12, 8));
    if let Some(preview) = preview {
        let new = preview.new.len();
        let conflicts = preview.conflicts.len();
        let counts = [
            (new, "New", "plus-circle", GREEN),
            (conflicts, "Already yours", "copy", AMBER),
            (preview.invalid, "Unreadable", "warning", RED),
        ];
        let mut body = vec![section("eye","#D66BFF","Preview",None),grid(3,counts.into_iter().map(|(count,title,icon,color)| {
            card(vec![
                line(vec![json!({"type":"icon","icon":icon,"size":16,"color":color}),json!({"type":"text","size":"title","bold":true,"text":count.to_string()})],6),
                dim(title),
            ],10,0)
        }).collect(),8)];
        if !preview.new_categories.is_empty() {
            let categories = preview
                .new_categories
                .iter()
                .take(6)
                .map(|name| truncate(name, 30))
                .collect::<Vec<_>>();
            body.push(label(&format!("New categories: {}", categories.join(", "))));
        }
        let shortcode = |snippet: &Value| json!({"type":"text","text":snippet["shortcut"],"mono":true,"bold":true,"color":"accent"});
        for snippet in preview.new.iter().take(5) {
            body.push(line(
                vec![
                    shortcode(snippet),
                    dim(truncate(snippet["text"].as_str().unwrap_or_default(), 44)),
                ],
                8,
            ));
        }
        if new > 5 {
            body.push(label(&format!("… and {} more", new - 5)));
        }
        if conflicts > 0 {
            body.push(json!({"type":"divider"}));
            body.push(json!({"type":"text","text":"Shortcuts you already have","bold":true}));
            for snippet in preview.conflicts.iter().take(5) {
                let shortcut = snippet["shortcut"]
                    .as_str()
                    .unwrap_or_default()
                    .to_lowercase();
                let mine = store
                    .search(&shortcut, None)
                    .into_iter()
                    .find(|candidate| {
                        candidate["shortcut"]
                            .as_str()
                            .is_some_and(|existing| existing.to_lowercase() == shortcut)
                    })
                    .and_then(|candidate| candidate["text"].as_str())
                    .unwrap_or_default();
                body.push(card(
                    vec![
                        shortcode(snippet),
                        label(&format!("Yours: {}", truncate(mine, 50))),
                        label(&format!(
                            "File: {}",
                            truncate(snippet["text"].as_str().unwrap_or_default(), 50)
                        )),
                    ],
                    8,
                    2,
                ));
            }
            if conflicts > 5 {
                body.push(label(&format!("… and {} more", conflicts - 5)));
            }
            let index = match preview.mode {
                ImportMode::Skip => 0,
                ImportMode::Replace => 1,
                ImportMode::Rename => 2,
            };
            body.push(json!({"type":"chips","id":"imode","options":["Skip (keep mine)","Replace mine","Keep both"],"selected":index}));
        }
        let can_import = new > 0 || (conflicts > 0 && !matches!(preview.mode, ImportMode::Skip));
        let caption = match preview.mode {
            _ if !can_import => "Nothing to import".into(),
            ImportMode::Replace if conflicts > 0 => format!("Import {new}, replace {conflicts}"),
            ImportMode::Rename => format!("Import {}", new + conflicts),
            _ => format!("Import {new}"),
        };
        body.push(grid(
            2,
            vec![
                button(
                    if can_import { "igo" } else { "inone" },
                    &caption,
                    Some("check"),
                    0,
                    Some(can_import),
                ),
                button("icancel", "Cancel", None, 0, None),
            ],
            6,
        ));
        rows.push(card(body, 12, 8));
    }
    rows.push(json!({"type":"spacer","size":6}));
    scroll(rows, 10, "import")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn notch_tile_sizes_show_the_engine_state_and_square_toggle() {
        let mut store = Store::load(
            std::env::temp_dir().join(format!("fenn-notch-tile-{}", std::process::id())),
        )
        .unwrap();
        let square = tile(&store, EngineStatus::On, 104, 88, 0.0);
        assert_eq!(square["type"], "column");
        assert_eq!(square["children"][1]["text"], "Text Expander");
        assert_eq!(square["children"][2]["children"][2], enabled_toggle(true));
        let wide = tile(&store, EngineStatus::On, 104, 36, 0.0);
        assert_eq!(wide["type"], "canvas");
        assert_eq!(wide["height"], 28);
        assert_eq!(wide["shapes"][0]["type"], "rect");
        assert_eq!(wide["shapes"][2]["text"], "Expander");
        assert_eq!(
            wide["shapes"][3]["text"],
            format!("{} ready", store.active_shortcuts().len())
        );
        store.edit("settings").unwrap()["enabled"] = json!(false);
        let square = tile(&store, EngineStatus::Off, 130, 104, 0.0);
        assert_eq!(square["children"][0]["children"][2]["text"], "Off");
        assert_eq!(square["children"][2]["children"][2], enabled_toggle(false));
        let wide = tile(&store, EngineStatus::Stopped("hook"), 130, 50, 0.0);
        assert_eq!(wide["shapes"][3]["text"], "Stopped");
    }

    #[test]
    #[ignore = "requires the Python runtime path in FENN_TEST_PYTHON"]
    fn matches_the_existing_fenn_pages_and_unmodified_tiles() {
        let python = std::env::var_os("FENN_TEST_PYTHON").expect("FENN_TEST_PYTHON");
        let output = Command::new(python)
            .args([
                "-c",
                r#"
import json, sys, tempfile
from datetime import datetime
sys.path.insert(0, 'tests')
from test_plugin import FakeApp, FakeExpander
from main import Controller
import store, views
original = store.fill
store.fill = lambda text, settings: original(text, settings, datetime(2026, 1, 2, 14, 5, 6))
with tempfile.TemporaryDirectory() as path:
    controller = Controller(FakeApp(path), FakeExpander())
    controller.apply()
    result = [views.home(controller), views.PAGE_ACTIONS, views.categories(controller)]
    for w, h in ((260, 104), (48, 36)):
        controller.app.tile_width, controller.app.tile_height = w, h
        result.append(views.tile(controller))
    controller.open_editor(controller.store.get('b:hello'))
    result.append(views.editor(controller))
    views.datetime = type('FrozenDateTime', (datetime,), {'now': classmethod(lambda cls: cls(2026,1,2,14,5,6))})
    result.append(views.settings(controller))
    result.append(views.export(controller))
    result.append(views.import_page(controller))
    sys.stdout.buffer.write(json.dumps(result, ensure_ascii=False).encode('utf-8'))
"#,
            ])
            .output()
            .expect("start legacy Python runtime");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let expected: Vec<Value> =
            serde_json::from_slice(&output.stdout).expect("legacy Fenn JSON");
        let store =
            Store::load(std::env::temp_dir().join(format!("fenn-view-{}", std::process::id())))
                .unwrap();
        let date = chrono::NaiveDate::from_ymd_opt(2026, 1, 2)
            .unwrap()
            .and_hms_opt(14, 5, 6)
            .unwrap();
        let mut actual = vec![
            home(
                &store,
                EngineStatus::On,
                Home {
                    query: "",
                    category: None,
                    shown: 40,
                    notice: None,
                    date,
                },
            ),
            page_actions(),
            categories(&store, &std::collections::HashMap::new(), None, "", None),
        ];
        for (width, height) in [(260, 104), (48, 36)] {
            actual.push(tile(&store, EngineStatus::On, width, height, 0.0));
        }
        let mut draft = store.snippet("b:hello").unwrap().clone();
        draft["lines"] = json!(["Hello! How are you?"]);
        actual.push(editor(
            &store,
            Editor {
                draft: &draft,
                error: None,
                message: None,
                confirm_delete: false,
                date,
            },
        ));
        actual.push(settings(
            &store,
            EngineStatus::On,
            Settings {
                date_custom: "",
                time_custom: "",
                excluded_input: "",
                hotkeys_taken: &[],
                confirmation: None,
                message: None,
                date,
                missing_builtins: 0,
            },
        ));
        actual.push(export(
            &store,
            &std::collections::HashSet::new(),
            None,
            None,
        ));
        actual.push(import(&store, "", None, None, None));
        fn compare(expected: &Value, actual: &Value, path: &str) {
            if let (Some(expected), Some(actual)) = (expected.as_object(), actual.as_object()) {
                assert_eq!(
                    expected.keys().collect::<Vec<_>>(),
                    actual.keys().collect::<Vec<_>>(),
                    "{path}"
                );
                for (key, value) in expected {
                    compare(value, &actual[key], &format!("{path}.{key}"));
                }
            } else if let (Some(expected), Some(actual)) = (expected.as_array(), actual.as_array())
            {
                assert_eq!(expected.len(), actual.len(), "{path}");
                for (index, (left, right)) in expected.iter().zip(actual).enumerate() {
                    compare(left, right, &format!("{path}[{index}]"));
                }
            } else if let (Some(expected), Some(actual)) = (expected.as_f64(), actual.as_f64()) {
                assert_eq!(expected, actual, "{path}");
            } else {
                assert_eq!(expected, actual, "{path}");
            }
        }
        compare(&json!(expected), &json!(actual), "views");
    }
}
