"""Every screen of Text Expander, and the notch tile.

Fenn renderer rules this file follows: a row inside a column has a spacer();
text inputs get a real width; a scrolling column comes last (fixed bars go
before it); page actions are listed right to left; a new scroll id starts at
the top; rows can't centre a group, so even button bars are grids.
"""

import time
from datetime import datetime

import fenn
import store as st

W = 556                      # usable page width
ROWS = 40                    # snippets per "Show more"
GREEN, RED, AMBER = "#3FB950", "#F85149", "#D29922"

PAGE_ACTIONS = [            # drawn right to left
    {"id": "go:settings", "icon": "gear", "tooltip": "Settings"},
    {"id": "go:categories", "icon": "folders", "tooltip": "Categories"},
    {"id": "go:home", "icon": "list-bullets", "tooltip": "Snippets"},
]

CHIP_NAMES = {st.EVERYDAY: "Everyday", st.BUSINESS: "Business", st.DEVELOPER: "Developer",
              st.SPECIAL: "Symbols", st.CUSTOM: "Mine"}
CAT_ICONS = {st.EVERYDAY: "chat-circle-text", st.BUSINESS: "briefcase", st.DEVELOPER: "code",
             st.SPECIAL: "asterisk", st.CUSTOM: "user"}
CAT_COLOURS = {st.EVERYDAY: "#4EA8FF", st.BUSINESS: "#E3A008", st.DEVELOPER: "#3FB950",
               st.SPECIAL: "#D66BFF", st.CUSTOM: "#FF7A59"}


# Small building blocks ------------------------------------------------------------------

def line(children, gap=8, align="center"):
    return fenn.row(list(children) + [fenn.spacer()], gap=gap, align=align)


def label(t):
    return fenn.text(t, size="small", color="dim", wrap=True)


def short(text, n=60):
    text = " ".join(text.split())
    return text if len(text) <= n else text[: n - 1] + "\u2026"


def badge(icon, colour, size=30, fill=False):
    """An icon on a soft tinted circle (drawn on a canvas so the tint can be any colour)."""
    r = size / 2
    return fenn.canvas(size, [fenn.circle(r, r, r, fill=colour + "2E"),
                              fenn.glyph(r, r, icon, size=int(size * 0.56), color=colour, fill=True if fill else None)],
                       width=size)


def section(icon, colour, title, sub=None, right=None):
    """A section header: tinted icon, title (and a line under it), optional control on the right."""
    words = [fenn.text(title, bold=True)] + ([label(sub)] if sub else [])
    parts = [badge(icon, colour, 28), fenn.column(words, gap=0), fenn.spacer()]
    return fenn.row(parts + ([right] if right else []), gap=10, align="center")


def setting_row(title, sub, control):
    return fenn.row([fenn.column([fenn.text(title), label(sub)] if sub else [fenn.text(title)], gap=0),
                     fenn.spacer(), control], gap=10, align="center")


def confirm_card(title, sub, yes_id, yes_label, no_id, no_label="Cancel"):
    return fenn.card([line([fenn.icon("warning", size=18, color=AMBER), fenn.text(title, bold=True)]),
                      label(sub),
                      fenn.grid(2, [fenn.button(yes_id, yes_label, icon="check", primary=True, width=0),
                                    fenn.button(no_id, no_label, width=0)], gap=6)], padding=12, gap=8)


def ago(ts, now=None):
    if not ts:
        return ""
    d = int((now or time.time()) - ts)
    if d < 60:
        return "just now"
    if d < 3600:
        return f"{d // 60} min ago"
    if d < 86400:
        return f"{d // 3600} h ago"
    return f"{d // 86400} d ago"


def status(c):
    """(colour, words) for the expansion engine."""
    if c.expander.error:
        return RED, c.expander.error
    if not c.store.settings["enabled"]:
        return "dim", "Off"
    if c.expander.running:
        return GREEN, "On"
    return AMBER, "Starting\u2026"


def trigger_words(settings):
    names = {"space": "Space", "tab": "Tab", "enter": "Enter"}
    t = [names[x] for x in st.TRIGGERS if x in settings["triggers"]]
    return " or ".join(t)


def pin_star(sid, pinned):
    return fenn.canvas(28, [fenn.circle(14, 14, 14, fill="#FFFFFF10"),
                            fenn.glyph(14, 14, "push-pin", size=15, color="accent" if pinned else "faint",
                                       fill=True if pinned else None)],
                       width=28, id=f"pin:{sid}", tooltip="Pinned \u00b7 click to unpin" if pinned else "Pin to the top")


def note(c):
    if not c.notice:
        return []
    colour = RED if c.notice_bad else GREEN
    return [fenn.card([line([fenn.icon("warning-circle" if c.notice_bad else "check-circle", size=16, color=colour,
                                       fill=True),
                             fenn.text(c.notice, size="small", color=colour, wrap=True)])], padding=8)]


def cat_colour(cid):
    return CAT_COLOURS.get(cid, "#8B95A7")


def cat_icon(cid):
    return CAT_ICONS.get(cid, "folder")


# Dashboard ---------------------------------------------------------------------------

def stat(value, name, icon=None, colour=None):
    head = [fenn.text(str(value), size="title", bold=True)]
    if icon:
        head = [fenn.icon(icon, size=16, color=colour or "accent")] + head
    return fenn.card([line(head, gap=6), fenn.text(name, size="small", color="dim")], padding=10, gap=0)


def chip_name(cat):
    """Short chip label: the short form for a default category that wasn't renamed."""
    default = next((d["name"] for d in st.DEFAULT_CATEGORIES if d["id"] == cat["id"]), None)
    return CHIP_NAMES[cat["id"]] if cat["name"] == default else short(cat["name"], 14)


def category_tabs(c):
    """(labels, keys) for the category chips."""
    keys = [None, "pinned", "recent"] + [x["id"] for x in c.store.categories]
    labels = ["All", "Pinned", "Recent"] + [chip_name(x) for x in c.store.categories]
    return labels, keys


def mini_stat(value, name, icon, colour):
    return fenn.column([line([fenn.icon(icon, size=14, color=colour), fenn.text(str(value), bold=True)], gap=5),
                        fenn.text(name, size="small", color="dim")], gap=0)


def snippet_row(c, s, cats_on, grouped=False):
    sid = s["id"]
    active = c.store.active(s, cats_on)
    if c.confirm == f"del:{sid}":
        return confirm_card(f"Delete {s['shortcut']}?",
                            "You can restore it in Settings." if s["builtin"] else "This can't be undone.",
                            f"delyes:{sid}", "Delete", "delno", "Keep")
    unset = s["personal"] and not s["text"]
    if unset:
        preview, pcol = "Not set yet \u00b7 click the pencil to add yours", AMBER
    else:
        preview, pcol = short(st.fill(s["text"], c.store.settings).replace("{cursor}", "|") if "{" in s["text"] else s["text"], 64), "dim"
    count = c.store.usage["counts"].get(sid, 0)
    tags = [] if grouped else [c.store.category_name(s["category"])]
    if count:
        tags.append(f"used {count}\u00d7")
    if not s["enabled"]:
        tags.append("off")
    elif not active and not unset:
        tags.append("category off")
    # No rows inside the text column (a row there would stretch); everything is cut to fit beside the controls.
    words = [fenn.text(s["shortcut"], bold=True, mono=True, color="accent" if active else "faint"),
             fenn.text(short(preview if unset else f"{s['name']} \u2014 {preview}", 44), size="small",
                       color=pcol if unset else ("text" if active else "dim"))]
    if tags:
        words.append(fenn.text(" \u00b7 ".join(tags), size="small", color="faint"))
    return fenn.card([
        fenn.row([badge(cat_icon(s["category"]), cat_colour(s["category"]) if active else "#8B95A7", 32),
                  fenn.column(words, gap=1),
                  fenn.spacer(),
                  pin_star(sid, s["pinned"]),
                  fenn.toggle(f"on:{sid}", s["enabled"], tooltip="Expand this snippet"),
                  fenn.button(f"edit:{sid}", icon="pencil-simple", tooltip="Edit"),
                  fenn.button(f"del:{sid}", icon="trash", tooltip="Delete")], gap=8, align="center"),
    ], padding=10)


def group_header(icon, colour, title, count):
    return line([fenn.icon(icon, size=14, color=colour, fill=True), fenn.text(title, size="small", bold=True, color="dim"),
                 fenn.text(str(count), size="small", color="faint")], gap=6)


def empty(icon, title, sub):
    return fenn.card([fenn.column([fenn.spacer(6), fenn.icon(icon, size=32, color="faint"),
                                   fenn.text(title, bold=True), label(sub), fenn.spacer(6)], gap=6, align="center")],
                     padding=12)


def home(c):
    s = c.store
    n = s.counts()
    colour, word = status(c)
    labels, keys = category_tabs(c)
    sel = keys.index(c.cat) if c.cat in keys else 0
    found = s.search(c.query, c.cat)
    cats_on = {x["id"] for x in s.categories if x["enabled"]}
    on = s.settings["enabled"]
    if c.expander.error:
        hint = "Turn it off and on again, or restart Fenn."
    elif on:
        hint = f"Type a shortcut, then press {trigger_words(s.settings)}."
    else:
        hint = "Turn on to expand shortcuts in any app."
    tint = GREEN if colour == GREEN else (RED if colour == RED else (AMBER if colour == AMBER else "#8B95A7"))
    top = [
        fenn.row([fenn.text_input("q", c.query, hint="Search shortcuts, names or text", width=W - 110, live=True),
                  fenn.spacer(), fenn.button("new", "New", icon="plus", primary=True)], gap=8, align="center"),
        fenn.card([fenn.row([badge("keyboard", tint, 38, fill=on),
                             fenn.column([fenn.text(f"Text expansion is {word.lower()}" if colour != RED else "Text expansion stopped",
                                                    bold=True, color=colour if colour != "dim" else "text"),
                                          label(c.expander.error or hint)], gap=0),
                             fenn.spacer(), fenn.toggle("enabled", on, tooltip="Turn text expansion on or off")],
                            gap=12, align="center"),
                   fenn.divider(),
                   fenn.grid(4, [mini_stat(n["total"], "Snippets", "stack", "#4EA8FF"),
                                 mini_stat(n["active"], "Active", "lightning", GREEN),
                                 mini_stat(n["pinned"], "Pinned", "push-pin", "#D66BFF"),
                                 mini_stat(n["used"], "Expanded", "chart-line-up", AMBER)], gap=8)], padding=12, gap=10),
        fenn.chips("cat", labels, sel),
    ] + note(c)
    rows = []
    if not found:
        if c.query:
            rows.append(empty("magnifying-glass", "No matches", f"Nothing has \u201c{short(c.query, 30)}\u201d in it."))
        elif c.cat == "recent":
            rows.append(empty("clock-counter-clockwise", "Nothing yet", "Snippets you expand show up here."))
        elif c.cat == "pinned":
            rows.append(empty("push-pin", "No pinned snippets", "Pin the ones you use most and they stay on top."))
        else:
            rows.append(empty("note-blank", "No snippets here", "Click New to add one."))
    grouped = c.cat is None and not c.query
    shown = found[: c.shown]
    if grouped:
        pinned = [x for x in shown if x["pinned"]]
        if pinned:
            rows.append(group_header("push-pin", "#D66BFF", "Pinned", len(pinned)))
            rows += [snippet_row(c, x, cats_on) for x in pinned]
        for cat in s.categories:
            items = [x for x in shown if not x["pinned"] and x["category"] == cat["id"]]
            if items:
                rows.append(group_header(cat_icon(cat["id"]), cat_colour(cat["id"]), cat["name"],
                                         sum(1 for x in found if not x["pinned"] and x["category"] == cat["id"])))
                rows += [snippet_row(c, x, cats_on, grouped=True) for x in items]
    else:
        rows += [snippet_row(c, x, cats_on) for x in shown]
    if len(found) > c.shown:
        rows.append(fenn.button("more", f"Show more ({len(found) - c.shown} left)", icon="caret-down", width=0))
    rows.append(fenn.spacer(4))
    return fenn.column(top + [fenn.column(rows, gap=6, scroll=True, id=f"list:{c.cat}")], gap=10)


# Editor -------------------------------------------------------------------------------

def editor(c):
    d = c.draft
    s = c.store
    is_new = d.get("id") is None
    cats = s.categories
    ci = next((i for i, x in enumerate(cats) if x["id"] == d["category"]), len(cats) - 1)
    lines = d["lines"]
    text = "\n".join(lines)
    preview = st.fill(text, s.settings).replace("{cursor}", "|") if text.strip() else ""
    err = s.validate(dict(d, text=text), d.get("id")) if c.tried_save else ""
    title = "New snippet" if is_new else f"Edit {d['shortcut'] or 'snippet'}"
    bar = fenn.row([badge("pencil-simple", cat_colour(d["category"]), 30),
                    fenn.text(short(title, 28), size="title", bold=True), fenn.spacer(),
                    fenn.button("cancel", "Cancel", width=90),
                    fenn.button("save", "Save", icon="check", primary=True, width=90)], gap=8, align="center")
    fixed = [bar]
    if err:
        fixed.append(fenn.card([line([fenn.icon("warning-circle", size=16, color=RED, fill=True),
                                      fenn.text(err, size="small", color=RED, wrap=True)])], padding=8))
    fixed += note(c)

    half = (W - 48) // 2
    text_rows = []
    for i, ln in enumerate(lines):
        parts = [fenn.text_input(f"ln:{i}", ln, hint="Text to type" if i == 0 else "Next line",
                                 width=W - 84 if len(lines) > 1 else W - 40, live=True)]
        if len(lines) > 1:
            parts.append(fenn.button(f"lndel:{i}", icon="x", tooltip="Remove this line"))
        text_rows.append(line(parts, gap=6))

    body = [
        fenn.card([
            section("lightning", "#4EA8FF", "Shortcut", "What you type, then Space. No spaces in it."),
            fenn.grid(2, [fenn.column([label("Shortcut"), fenn.text_input("f:shortcut", d["shortcut"], hint="/hello",
                                                                          width=half, live=True)], gap=4),
                          fenn.column([label("Name"), fenn.text_input("f:name", d["name"], hint="Greeting",
                                                                      width=half, live=True)], gap=4)], gap=12),
        ], padding=12, gap=10),
        fenn.card([
            section("text-align-left", GREEN, "Text", "Press Enter in a line to start the next one."),
        ] + text_rows + [
            fenn.grid(5, [fenn.button("lnadd", "Line", icon="plus", width=0),
                          fenn.button("tok:date", "Date", icon="calendar-blank", width=0, tooltip="Today's date, when typed"),
                          fenn.button("tok:time", "Time", icon="clock", width=0, tooltip="The time, when typed"),
                          fenn.button("tok:datetime", "Both", icon="calendar-dots", width=0, tooltip="Date and time"),
                          fenn.button("tok:cursor", "Cursor", icon="cursor-text", width=0,
                                      tooltip="Where the cursor lands after the text is typed")], gap=6),
        ], padding=12, gap=8),
    ]
    if preview:
        body.append(fenn.card([line([fenn.icon("eye", size=16, color="accent"), fenn.text("Preview", size="small", bold=True,
                                                                                         color="dim")], gap=6),
                               fenn.text(preview, wrap=True)], padding=12, gap=6))
    body.append(fenn.card([
        section("folder", AMBER, "Details"),
        label("Category"),
        fenn.chips("dcat", [chip_name(x) for x in cats], ci),
        label("Description (optional)"),
        fenn.text_input("f:description", d["description"], hint="What it's for", width=W - 24, live=True),
        fenn.grid(2, [fenn.toggle("f:enabled", d["enabled"], "Enabled"), fenn.toggle("f:pinned", d["pinned"], "Pinned")], gap=8),
    ], padding=12, gap=8))
    if not is_new:
        if c.confirm == f"del:{d['id']}":
            body.append(confirm_card(f"Delete {d['shortcut']}?", "You can restore built-ins in Settings.",
                                     f"delyes:{d['id']}", "Delete", "delno", "Keep"))
        body.append(fenn.grid(2, [fenn.button("dup", "Duplicate", icon="copy", width=0),
                                  fenn.button(f"del:{d['id']}", "Delete", icon="trash", width=0)], gap=6))
    body.append(fenn.spacer(6))
    return fenn.column(fixed + [fenn.column(body, gap=10, scroll=True, id=f"edit:{d.get('id') or 'new'}")], gap=10)


# Categories ---------------------------------------------------------------------------

def page_title(icon, title, sub):
    return fenn.row([badge(icon, "#8B95A7", 34), fenn.column([fenn.text(title, size="title", bold=True), label(sub)], gap=0),
                     fenn.spacer()], gap=10, align="center")


def categories(c):
    s = c.store
    per = {}
    for x in s.snippets:
        per[x["category"]] = per.get(x["category"], 0) + 1
    rows = [page_title("folders", "Categories", "Turn a whole group on or off, rename it, or add your own.")]
    rows += note(c)
    for x in s.categories:
        cid = x["id"]
        name = c.cat_names.get(cid, x["name"])
        if c.confirm == f"cdel:{cid}":
            rows.append(confirm_card(f"Delete \u201c{x['name']}\u201d?",
                                     f"Its {per.get(cid, 0)} snippets move to My Custom Snippets.",
                                     f"cdelyes:{cid}", "Delete", "cdelno", "Keep"))
            continue
        tools = [fenn.button(f"cview:{cid}", icon="arrow-right", tooltip="Show its snippets")]
        if cid != st.CUSTOM:
            tools.insert(0, fenn.button(f"cdel:{cid}", icon="trash", tooltip="Delete category"))
        else:
            tools.insert(0, fenn.canvas(28, [], width=28))      # keeps the switches lined up
        body = [fenn.row([badge(cat_icon(cid), cat_colour(cid) if x["enabled"] else "#8B95A7", 32),
                          fenn.column([fenn.text_input(f"cname:{cid}", name, width=W - 290, live=True),
                                       fenn.text(f"{per.get(cid, 0)} snippets" + ("" if x["enabled"] else " \u00b7 off"),
                                                 size="small", color="faint")], gap=2),
                          fenn.spacer(),
                          fenn.toggle(f"cen:{cid}", x["enabled"], tooltip="Expand this category's snippets")] + tools,
                         gap=8, align="center")]
        if name != x["name"]:
            body.append(fenn.grid(2, [fenn.button(f"cren:{cid}", "Rename", icon="check", primary=True, width=0),
                                      fenn.button(f"cundo:{cid}", "Cancel", width=0)], gap=6))
        rows.append(fenn.card(body, padding=10, gap=8))
    rows.append(fenn.card([
        section("folder-plus", GREEN, "New category"),
        fenn.row([fenn.text_input("cnew", c.new_cat, hint="For example: Support replies", width=W - 130, live=True),
                  fenn.spacer(), fenn.button("cadd", "Add", icon="plus", primary=True, width=86)], gap=8, align="center"),
    ], padding=12, gap=8))
    rows += [label("Deleting a category moves its snippets to My Custom Snippets. To move one snippet, edit it and pick "
                   "another category."), fenn.spacer(6)]
    return fenn.column(rows, gap=8, scroll=True, id="categories")


# Settings -----------------------------------------------------------------------------

def format_chips(cid, formats, current, kind):
    when = datetime(2026, 12, 4, 14, 30, 5)
    labels = [st.now_text(kind, f, when) for f in formats]
    sel = formats.index(current) if current in formats else len(formats)
    return fenn.chips(cid, labels + ["Custom"], sel)


def settings(c):
    s = c.store
    cfg = s.settings
    colour, word = status(c)
    missing = len(s.missing_builtins())
    now = datetime.now()
    rows = [page_title("gear", "Settings", "Everything stays on this PC.")] + note(c)

    rows.append(fenn.card([
        section("power", GREEN if cfg["enabled"] else "#8B95A7", "Text expansion",
                c.expander.error or ("On \u00b7 listening for shortcuts" if word == "On" else word),
                fenn.toggle("enabled", cfg["enabled"])),
        fenn.divider(),
        setting_row("Turn on when Fenn starts", "Off: it starts switched off each time.", fenn.toggle("start_on", cfg["start_on"])),
    ], padding=12, gap=10))

    rows.append(fenn.card([
        section("keyboard", "#4EA8FF", "Expand when I press", "Space types a space after the text."),
        fenn.grid(3, [fenn.card([fenn.toggle(f"trig:{t}", t in cfg["triggers"], t.capitalize())], padding=8)
                      for t in st.TRIGGERS], gap=8),
        label("Tab and Enter expand without being sent, so Enter won't post a chat message by accident."),
    ], padding=12, gap=10))

    rows.append(fenn.card([
        section("calendar-blank", AMBER, "Date format", f"/date and {{date}} type {st.now_text('date', cfg['date_format'], now)}"),
        format_chips("df", st.DATE_FORMATS, cfg["date_format"], "date"),
        fenn.row([fenn.text_input("dfc", c.date_custom, hint="Your own, e.g. %d.%m.%Y", width=W - 130, live=True),
                  fenn.spacer(), fenn.button("dfset", "Use", width=86)], gap=8, align="center"),
        fenn.divider(),
        section("clock", AMBER, "Time format", f"/time and {{time}} type {st.now_text('time', cfg['time_format'], now)}"),
        format_chips("tf", st.TIME_FORMATS, cfg["time_format"], "time"),
        fenn.row([fenn.text_input("tfc", c.time_custom, hint="Your own, e.g. %H.%M", width=W - 130, live=True),
                  fenn.spacer(), fenn.button("tfset", "Use", width=86)], gap=8, align="center"),
        label("%d day \u00b7 %m month \u00b7 %b month name \u00b7 %Y year \u00b7 %H hour (24h) \u00b7 %I hour (12h) \u00b7 "
              "%M minutes \u00b7 %p AM/PM. A snippet can use its own: {date:%Y}."),
    ], padding=12, gap=10))

    excl = [section("prohibit", RED, "Never expand in",
                    "Password fields, sign-in and UAC prompts, admin windows, Fenn and password managers are always skipped.")]
    for i, name in enumerate(cfg["excluded"]):
        excl.append(fenn.card([line([fenn.icon("app-window", size=16, color="dim"), fenn.text(name, mono=True), fenn.spacer(),
                                     fenn.button(f"exdel:{i}", icon="x", tooltip="Remove")])], padding=6))
    excl.append(fenn.row([fenn.text_input("exin", c.excl_input, hint="Program file, e.g. code.exe", width=W - 130, live=True),
                          fenn.spacer(), fenn.button("exadd", "Add", icon="plus", width=86)], gap=8, align="center"))
    rows.append(fenn.card(excl, padding=12, gap=8))

    snip = [section("stack", "#D66BFF", "Snippets", "Back up, move to another PC, or undo changes to the built-ins."),
            fenn.grid(2, [fenn.button("go:import", "Import", icon="download-simple", width=0),
                          fenn.button("go:export", "Export", icon="upload-simple", width=0)], gap=6),
            fenn.grid(2, [fenn.button("restore", f"Restore {missing} deleted" if missing else "Built-ins complete",
                                      icon="arrow-counter-clockwise", width=0),
                          fenn.button("reset", "Reset built-ins", icon="arrows-counter-clockwise", width=0)], gap=6)]
    if c.confirm == "reset":
        snip.append(confirm_card("Reset every built-in snippet?",
                                 "Your own snippets and the details you filled in (/email, /phone, /address, /sign) are kept.",
                                 "resetyes", "Reset", "resetno"))
    rows.append(fenn.card(snip, padding=12, gap=8))

    usage = [section("chart-line-up", AMBER, "Usage history",
                     f"{s.usage['total']} expansions counted. Only counts are kept, never what you type."),
             fenn.button("clear", "Clear usage history", icon="broom", width=0)]
    if c.confirm == "clear":
        usage.append(confirm_card("Clear the usage history?", "Counts and the Recent list start again from zero.",
                                  "clearyes", "Clear", "clearno"))
    rows.append(fenn.card(usage, padding=12, gap=8))

    rows.append(fenn.card([
        section("shield-check", GREEN, "Privacy"),
        label("Keys are checked on this PC as you type and forgotten straight away: only the last few characters are held "
              "in memory to spot a shortcut. Nothing is logged, saved or sent anywhere, and the keyboard listener runs only "
              "while expansion is on."),
    ], padding=12, gap=8))
    rows.append(fenn.spacer(6))
    return fenn.column(rows, gap=10, scroll=True, id="settings")


# Import / export ----------------------------------------------------------------------

def export(c):
    s = c.store
    rows = [page_title("upload-simple", "Export snippets", "A JSON file for a backup or another PC.")] + note(c)
    per = {}
    for x in s.snippets:
        per[x["category"]] = per.get(x["category"], 0) + 1
    picks = [section("check-square", "#4EA8FF", "Pick categories", "Or export everything.")]
    for x in s.categories:
        picks.append(fenn.row([badge(cat_icon(x["id"]), cat_colour(x["id"]), 26),
                               fenn.text(x["name"]), fenn.text(str(per.get(x["id"], 0)), size="small", color="faint"),
                               fenn.spacer(), fenn.toggle(f"xsel:{x['id']}", x["id"] in c.export_sel)], gap=10, align="center"))
    rows.append(fenn.card(picks, padding=12, gap=8))
    rows.append(fenn.grid(2, [fenn.button("xall", f"Export all ({len(s.snippets)})", icon="upload-simple", primary=True, width=0),
                              fenn.button("xsel", f"Export selected ({sum(per.get(i, 0) for i in c.export_sel)})", width=0)],
                          gap=6))
    if c.last_export:
        rows.append(fenn.card([section("file-text", GREEN, "Saved", short(c.last_export, 80)),
                               fenn.button("xopen", "Open folder", icon="folder-open", width=0)], padding=12, gap=8))
    rows.append(fenn.spacer(6))
    return fenn.column(rows, gap=10, scroll=True, id="export")


def import_page(c):
    rows = [page_title("download-simple", "Import snippets", "You see a preview first. Nothing changes until you confirm.")]
    rows += note(c)
    src = [section("file-arrow-down", "#4EA8FF", "File", "Paste the full path of a .json export."),
           fenn.row([fenn.text_input("ipath", c.import_path, hint=r"C:\Users\you\Documents\snippets.json",
                                     width=W - 130, live=True),
                     fenn.spacer(), fenn.button("ipreview", "Preview", primary=True, width=86)], gap=8, align="center")]
    if c.latest_export:
        src.append(fenn.button("ilatest", f"Use my latest export ({c.latest_export[1]})", icon="clock-counter-clockwise", width=0))
    rows.append(fenn.card(src, padding=12, gap=8))
    p = c.plan
    if p:
        n_new, n_conf = len(p["new"]), len(p["conflicts"])
        card = [section("eye", "#D66BFF", "Preview"),
                fenn.grid(3, [stat(n_new, "New", "plus-circle", GREEN), stat(n_conf, "Already yours", "copy", AMBER),
                              stat(p["invalid"], "Unreadable", "warning", RED)], gap=8)]
        if p["new_categories"]:
            card.append(label("New categories: " + ", ".join(short(n, 30) for n in p["new_categories"][:6])))
        for x in p["new"][:5]:
            card.append(line([fenn.text(x["shortcut"], mono=True, bold=True, color="accent"),
                              fenn.text(short(x["text"], 44), size="small", color="dim")]))
        if n_new > 5:
            card.append(label(f"\u2026 and {n_new - 5} more"))
        if n_conf:
            card.append(fenn.divider())
            card.append(fenn.text("Shortcuts you already have", bold=True))
            for x in p["conflicts"][:5]:
                mine = c.store.by_shortcut(x["shortcut"])
                card.append(fenn.card([fenn.text(x["shortcut"], mono=True, bold=True, color="accent"),
                                       label(f"Yours: {short(mine['text'] if mine else '', 50)}"),
                                       label(f"File: {short(x['text'], 50)}")], padding=8, gap=2))
            if n_conf > 5:
                card.append(label(f"\u2026 and {n_conf - 5} more"))
            card.append(fenn.chips("imode", ["Skip (keep mine)", "Replace mine", "Keep both"],
                                   ["skip", "replace", "rename"].index(c.import_mode)))
        go = {"skip": f"Import {n_new}", "replace": f"Import {n_new}, replace {n_conf}",
              "rename": f"Import {n_new + n_conf}"}[c.import_mode if n_conf else "skip"]
        can = n_new or (n_conf and c.import_mode != "skip")
        card.append(fenn.grid(2, [fenn.button("igo" if can else "inone", go if can else "Nothing to import",
                                              icon="check", primary=bool(can), width=0),
                                  fenn.button("icancel", "Cancel", width=0)], gap=6))
        rows.append(fenn.card(card, padding=12, gap=8))
    rows.append(fenn.spacer(6))
    return fenn.column(rows, gap=10, scroll=True, id="import")


# Tile ---------------------------------------------------------------------------------

def tile(c):
    s = c.store
    colour, word = status(c)
    n = s.counts()
    on = s.settings["enabled"]
    tint = GREEN if colour == GREEN else (RED if colour == RED else (AMBER if colour == AMBER else "#8B95A7"))
    last = s.usage["recent"][0] if s.usage["recent"] else None
    snip = s.get(last) if last else None
    last_line = (f"Last: {snip['shortcut']} \u00b7 {ago(s.usage['last'].get(last))}" if snip else
                 f"{n['active']} shortcuts ready")
    w = c.app.tile_width or 130
    h = c.app.tile_height or 104
    word_node = fenn.text(word if colour != RED else "Stopped", bold=True, color=colour if colour != "dim" else "dim")
    if w >= 240:
        return fenn.column([
            fenn.row([badge("keyboard", tint, 34, fill=on),
                      fenn.column([fenn.text("Text Expander", bold=True), word_node], gap=0),
                      fenn.spacer(), fenn.toggle("enabled", on)], gap=10, align="center"),
            fenn.text(last_line, size="small", color="dim"),
        ], gap=6)
    if h >= 90:
        return fenn.column([
            line([badge("keyboard", tint, 28, fill=on), word_node], gap=6),
            fenn.text(f"{n['active']} active", size="small", color="dim"),
            fenn.toggle("enabled", on),
        ], gap=4)
    return fenn.row([badge("keyboard", tint, 30, fill=on),
                     fenn.column([word_node, fenn.text(f"{n['active']} active", size="small", color="dim")], gap=0),
                     fenn.spacer()], gap=8, align="center")
