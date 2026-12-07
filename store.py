"""Snippets, categories, settings and usage counts, kept as JSON in Fenn's data folder.

Nothing typed is ever stored here: usage keeps only how many times each snippet
expanded and which ones were used last.
"""

import json
import re
import time
import uuid
from datetime import datetime, timedelta

EVERYDAY, BUSINESS, DEVELOPER, SPECIAL, CUSTOM = "everyday", "business", "developer", "special", "custom"

DEFAULT_CATEGORIES = [
    {"id": EVERYDAY, "name": "Everyday Communication", "enabled": True},
    {"id": BUSINESS, "name": "Business & Professional", "enabled": True},
    {"id": DEVELOPER, "name": "Developer", "enabled": True},
    {"id": SPECIAL, "name": "Special Characters", "enabled": True},
    {"id": CUSTOM, "name": "My Custom Snippets", "enabled": True},
]


def _b(sid, shortcut, name, text, cat, desc="", personal=False):
    return {"id": "b:" + sid, "name": name, "shortcut": shortcut, "text": text, "category": cat,
            "description": desc, "enabled": True, "pinned": False, "builtin": True, "personal": personal}


# Personal details ship empty: they expand only after you fill them in.
DEFAULT_SNIPPETS = [
    _b("hello", "/hello", "Hello", "Hello! How are you?", EVERYDAY),
    _b("hi", "/hi", "Hi", "Hi there!", EVERYDAY),
    _b("thanks", "/thanks", "Thanks", "Thank you so much!", EVERYDAY),
    _b("welcome", "/welcome", "You're welcome", "You're welcome!", EVERYDAY),
    _b("sorry", "/sorry", "Sorry", "Sorry for the inconvenience.", EVERYDAY),
    _b("brb", "/brb", "Be right back", "Be right back.", EVERYDAY),
    _b("omw", "/omw", "On my way", "On my way!", EVERYDAY),
    _b("np", "/np", "No problem", "No problem!", EVERYDAY),
    _b("date", "/date", "Today's date", "{date}", EVERYDAY, "The date when you type it, in your date format"),
    _b("time", "/time", "Current time", "{time}", EVERYDAY, "The time when you type it, in your time format"),
    _b("datetime", "/datetime", "Date and time", "{datetime}", EVERYDAY, "Date and time when you type it"),
    _b("email", "/email", "My email", "", BUSINESS, "Your email address", True),
    _b("phone", "/phone", "My phone", "", BUSINESS, "Your phone number", True),
    _b("address", "/address", "My address", "", BUSINESS, "Your postal address", True),
    _b("sign", "/sign", "My signature", "", BUSINESS, "Your email signature", True),
    _b("regards", "/regards", "Best regards", "Best regards,", BUSINESS),
    _b("followup", "/followup", "Follow-up", "I'm following up on my previous message. "
       "Please let me know if there are any updates.", BUSINESS),
    _b("invoice", "/invoice", "Invoice attached", "Please find the attached invoice for your reference. "
       "Let me know if you have any questions.", BUSINESS),
    _b("payment", "/payment", "Payment reminder", "This is a friendly reminder that the payment is due. "
       "Please let me know once it has been processed.", BUSINESS),
    _b("meeting", "/meeting", "Meeting request", "Could we schedule a meeting to discuss this further? "
       "Please share a time that works for you.", BUSINESS),
    _b("console", "/console", "console.log", "console.log()", DEVELOPER),
    _b("arrow", "/arrow", "Arrow", "=>", DEVELOPER),
    _b("fn", "/fn", "Function", "function () {}", DEVELOPER),
    _b("todo", "/todo", "TODO comment", "// TODO:", DEVELOPER),
    _b("fixme", "/fixme", "FIXME comment", "// FIXME:", DEVELOPER),
    _b("gitstatus", "/gitstatus", "git status", "git status", DEVELOPER),
    _b("gitpull", "/gitpull", "git pull", "git pull", DEVELOPER),
    _b("npmdev", "/npmdev", "npm run dev", "npm run dev", DEVELOPER),
    _b("copy", "/copy", "Copyright", "©", SPECIAL),
    _b("reg", "/reg", "Registered", "®", SPECIAL),
    _b("tm", "/tm", "Trademark", "™", SPECIAL),
    _b("check", "/check", "Check mark", "✓", SPECIAL),
    _b("cross", "/cross", "Cross", "✕", SPECIAL),
    _b("arrowright", "/arrowright", "Right arrow", "→", SPECIAL),
    _b("degree", "/degree", "Degree", "°", SPECIAL),
    _b("rupee", "/rupee", "Rupee", "₹", SPECIAL),
    _b("bullet", "/bullet", "Bullet", "•", SPECIAL),
]

DATE_FORMATS = ["%d/%m/%Y", "%m/%d/%Y", "%Y-%m-%d", "%d %b %Y", "%b %d, %Y"]
TIME_FORMATS = ["%I:%M %p", "%H:%M", "%I:%M:%S %p", "%H:%M:%S"]
TRIGGERS = ["space", "tab", "enter"]

DEFAULT_SETTINGS = {
    "enabled": True,              # expansion on or off
    "start_on": True,             # turn expansion on whenever Fenn starts
    "triggers": ["space"],
    "date_format": DATE_FORMATS[0],
    "time_format": TIME_FORMATS[0],
    "excluded": [],               # extra programs (exe names) where nothing expands
    "hotkey_search": True,        # Ctrl+Alt+Shift+F
    "hotkey_pause": True,         # Ctrl+Alt+Shift+P
}

MAX_SHORTCUT = 32
MAX_TEXT = 20000
TOKEN = re.compile(r"\{(date|time|datetime)(?:([+-]\d{1,4})(w?))?(?::([^{}]*))?\}")     # {date+7}, {date-2w:%d %b}


def now_text(kind, fmt, when=None):
    when = when or datetime.now()
    try:
        out = when.strftime(fmt)
        return out if out else when.strftime(DEFAULT_SETTINGS[kind + "_format"])
    except (ValueError, KeyError):
        return when.strftime(DATE_FORMATS[0] if kind == "date" else TIME_FORMATS[0])


def fill(text, settings, when=None):
    """Fills {date}, {time}, {datetime}, {date:%Y} and {date+7} / {date-2w} at expansion time."""
    now = when or datetime.now()

    def sub(m):
        kind, shift, weeks, fmt = m.groups()
        when = now + timedelta(days=int(shift or 0) * (7 if weeks else 1))
        if fmt:
            return now_text("date", fmt, when)
        if kind == "datetime":
            return f"{now_text('date', settings['date_format'], when)} {now_text('time', settings['time_format'], when)}"
        return now_text(kind, settings[kind + "_format"], when)

    return TOKEN.sub(sub, text)


def check_format(fmt):
    """An error message for a strftime format, or "" when it is fine."""
    fmt = fmt.strip()
    if not fmt:
        return "Enter a format."
    if "%" not in fmt:
        return "A format needs at least one code, such as %d or %H."
    try:
        datetime(2026, 1, 2, 3, 4, 5).strftime(fmt)
    except ValueError:
        return "That format has a code Windows doesn't know."
    return ""


def clean_shortcut(s):
    return re.sub(r"\s+", "", str(s or ""))[:MAX_SHORTCUT]


def _bool(v, default):
    return v if isinstance(v, bool) else default


def _str(v, limit=200):
    return str(v)[:limit] if isinstance(v, (str, int, float)) else ""


class Store:
    def __init__(self, load, save):
        self._load, self._save = load, save
        self.dirty = set()
        self.categories = self._load_categories(load("categories", None))
        self.snippets = self._load_snippets(load("snippets", None))
        self.settings = self._load_settings(load("settings", None))
        self.usage = self._load_usage(load("usage", None))
        for name in ("categories", "snippets", "settings", "usage"):
            if load(name, None) is None:          # first run (or an unreadable file): write a fresh one
                self.dirty.add(name)

    # Loading (every value checked, so a hand-edited file can't break the plugin) -------

    def _load_categories(self, raw):
        if not isinstance(raw, list):
            return [dict(c) for c in DEFAULT_CATEGORIES]
        out, seen = [], set()
        for c in raw:
            if isinstance(c, dict) and isinstance(c.get("id"), str) and c["id"] not in seen and _str(c.get("name")):
                seen.add(c["id"])
                out.append({"id": c["id"], "name": _str(c["name"], 40), "enabled": _bool(c.get("enabled"), True)})
        if CUSTOM not in seen:
            out.append(dict(DEFAULT_CATEGORIES[-1]))
        return out

    def _load_snippets(self, raw):
        if not isinstance(raw, list):
            return [dict(s) for s in DEFAULT_SNIPPETS]
        cats = {c["id"] for c in self.categories}
        out, ids = [], set()
        for s in raw:
            if not isinstance(s, dict):
                continue
            sid = s.get("id") if isinstance(s.get("id"), str) else "u:" + uuid.uuid4().hex[:10]
            short = clean_shortcut(s.get("shortcut"))
            if sid in ids or not short:
                continue
            ids.add(sid)
            out.append({"id": sid, "name": _str(s.get("name"), 60) or short, "shortcut": short,
                        "text": _str(s.get("text"), MAX_TEXT), "category": s.get("category") if s.get("category") in cats else CUSTOM,
                        "description": _str(s.get("description"), 200), "enabled": _bool(s.get("enabled"), True),
                        "pinned": _bool(s.get("pinned"), False), "builtin": _bool(s.get("builtin"), False),
                        "personal": _bool(s.get("personal"), False)})
        return out

    def _load_settings(self, raw):
        st = json.loads(json.dumps(DEFAULT_SETTINGS))
        if isinstance(raw, dict):
            for k in ("enabled", "start_on", "hotkey_search", "hotkey_pause"):
                st[k] = _bool(raw.get(k), st[k])
            if isinstance(raw.get("triggers"), list):
                t = [x for x in TRIGGERS if x in raw["triggers"]]
                st["triggers"] = t or ["space"]
            for k in ("date_format", "time_format"):
                if isinstance(raw.get(k), str) and not check_format(raw[k]):
                    st[k] = raw[k]
            if isinstance(raw.get("excluded"), list):
                st["excluded"] = [e.lower()[:80] for e in raw["excluded"] if isinstance(e, str) and e.strip()][:100]
        return st

    def _load_usage(self, raw):
        u = {"counts": {}, "last": {}, "recent": [], "total": 0}
        if isinstance(raw, dict):
            ids = {s["id"] for s in self.snippets}
            for k in ("counts", "last"):
                if isinstance(raw.get(k), dict):
                    u[k] = {i: v for i, v in raw[k].items() if i in ids and isinstance(v, (int, float))}
            if isinstance(raw.get("recent"), list):
                u["recent"] = [i for i in raw["recent"] if i in ids][:10]
            if isinstance(raw.get("total"), int):
                u["total"] = raw["total"]
        return u

    # Saving --------------------------------------------------------------------------

    def touch(self, *names):
        self.dirty.update(names or ("snippets",))

    def flush(self):
        for name in sorted(self.dirty):
            self._save(name, getattr(self, name))
        self.dirty.clear()

    # Lookups -------------------------------------------------------------------------

    def get(self, sid):
        for s in self.snippets:
            if s["id"] == sid:
                return s
        return None

    def category(self, cid):
        for c in self.categories:
            if c["id"] == cid:
                return c
        return None

    def category_name(self, cid):
        c = self.category(cid)
        return c["name"] if c else "My Custom Snippets"

    def by_shortcut(self, shortcut, except_id=None):
        low = shortcut.lower()
        for s in self.snippets:
            if s["shortcut"].lower() == low and s["id"] != except_id:
                return s
        return None

    def active(self, s, cats=None):
        """Expands when typed: on, in a category that's on, and with text."""
        cats = cats if cats is not None else {c["id"] for c in self.categories if c["enabled"]}
        return s["enabled"] and s["category"] in cats and bool(s["text"])

    def table(self):
        """Shortcut (lower case) -> snippet id, for the snippets that expand."""
        cats = {c["id"] for c in self.categories if c["enabled"]}
        return {s["shortcut"].lower(): s["id"] for s in self.snippets if self.active(s, cats)}

    def counts(self):
        cats = {c["id"] for c in self.categories if c["enabled"]}
        return {"total": len(self.snippets), "active": sum(1 for s in self.snippets if self.active(s, cats)),
                "pinned": sum(1 for s in self.snippets if s["pinned"]), "used": self.usage["total"]}

    def search(self, query="", category=None):
        """Snippets matching a query (shortcut, name, text, description) in a category,
        or "pinned" / "recent". Pinned first, then by shortcut."""
        q = query.strip().lower()
        if category == "recent":
            pool = [s for s in (self.get(i) for i in self.usage["recent"]) if s]
        elif category == "pinned":
            pool = [s for s in self.snippets if s["pinned"]]
        elif category:
            pool = [s for s in self.snippets if s["category"] == category]
        else:
            pool = self.snippets
        if q:
            pool = [s for s in pool if q in s["shortcut"].lower() or q in s["name"].lower()
                    or q in s["text"].lower() or q in s["description"].lower()]
        if category == "recent":
            return pool
        return sorted(pool, key=lambda s: (not s["pinned"], s["shortcut"].lower()))

    # Snippets ------------------------------------------------------------------------

    def validate(self, d, except_id=None):
        """An error message for a snippet draft, or ""."""
        raw = str(d.get("shortcut", "")).strip()
        short = clean_shortcut(raw)
        if re.search(r"\s", raw):
            return "A shortcut can't contain spaces."
        if len(short) < 2:
            return "The shortcut needs at least 2 characters, for example /hello."
        if len(raw) > MAX_SHORTCUT:
            return f"Keep the shortcut under {MAX_SHORTCUT + 1} characters."
        other = self.by_shortcut(short, except_id)
        if other:
            return f"{other['shortcut']} is already used by “{other['name']}”."
        if not d.get("text") and not d.get("personal"):
            return "Add the text to type."
        if len(d.get("text", "")) > MAX_TEXT:
            return "That text is too long."
        return ""

    def save_snippet(self, d, sid=None):
        """Creates (sid None) or updates a snippet from a validated draft. Returns it."""
        fields = {"name": d.get("name", "").strip()[:60] or clean_shortcut(d["shortcut"]),
                  "shortcut": clean_shortcut(d["shortcut"]), "text": d.get("text", "")[:MAX_TEXT],
                  "category": d.get("category") if self.category(d.get("category")) else CUSTOM,
                  "description": d.get("description", "").strip()[:200],
                  "enabled": bool(d.get("enabled", True)), "pinned": bool(d.get("pinned", False))}
        s = self.get(sid) if sid else None
        if s:
            s.update(fields)
        else:
            s = dict(fields, id="u:" + uuid.uuid4().hex[:10], builtin=False, personal=False)
            self.snippets.append(s)
        self.touch("snippets")
        return s

    def free_shortcut(self, base):
        base = clean_shortcut(base)[:MAX_SHORTCUT - 3] or "/new"
        n = 2
        while self.by_shortcut(f"{base}{n}"):
            n += 1
        return f"{base}{n}"

    def duplicate(self, sid):
        s = self.get(sid)
        if not s:
            return None
        copy = dict(s, id="u:" + uuid.uuid4().hex[:10], shortcut=self.free_shortcut(s["shortcut"]),
                    name=(s["name"] + " (copy)")[:60], builtin=False, personal=False, pinned=False)
        self.snippets.insert(self.snippets.index(s) + 1, copy)
        self.touch("snippets")
        return copy

    def delete(self, sid):
        s = self.get(sid)
        if s:
            self.snippets.remove(s)
            for k in ("counts", "last"):
                self.usage[k].pop(sid, None)
            if sid in self.usage["recent"]:
                self.usage["recent"].remove(sid)
            self.touch("snippets", "usage")
        return s

    def set_flag(self, sid, key, value):
        s = self.get(sid)
        if s and key in ("enabled", "pinned"):
            s[key] = bool(value)
            self.touch("snippets")
        return s

    def missing_builtins(self):
        have = {s["id"] for s in self.snippets}
        return [d for d in DEFAULT_SNIPPETS if d["id"] not in have]

    def restore_builtins(self, reset=False):
        """Puts back deleted built-ins; with reset, also undoes edits to them (personal
        snippets keep the details you entered). Returns how many changed."""
        changed = 0
        for d in DEFAULT_SNIPPETS:
            if not self.category(d["category"]):
                self.categories.insert(min(len(self.categories) - 1, 4),
                                       next(dict(c) for c in DEFAULT_CATEGORIES if c["id"] == d["category"]))
                self.touch("categories")
            s = self.get(d["id"])
            if s is None:
                taken = self.by_shortcut(d["shortcut"])
                new = dict(d)
                if taken:
                    new["shortcut"] = self.free_shortcut(d["shortcut"])
                self.snippets.append(new)
                changed += 1
            elif reset:
                keep = {"text": s["text"]} if d["personal"] else {}
                fresh = dict(d, **keep)
                if self.by_shortcut(d["shortcut"], s["id"]):
                    fresh["shortcut"] = s["shortcut"]
                if any(s.get(k) != v for k, v in fresh.items()):
                    s.update(fresh)
                    changed += 1
        if changed:
            self.touch("snippets")
        return changed

    # Categories -----------------------------------------------------------------------

    def add_category(self, name):
        name = name.strip()[:40]
        if not name:
            return None, "Enter a name."
        if any(c["name"].lower() == name.lower() for c in self.categories):
            return None, "There's already a category with that name."
        c = {"id": "c:" + uuid.uuid4().hex[:8], "name": name, "enabled": True}
        self.categories.append(c)
        self.touch("categories")
        return c, ""

    def rename_category(self, cid, name):
        name = name.strip()[:40]
        c = self.category(cid)
        if not c or not name:
            return "Enter a name."
        if any(o["name"].lower() == name.lower() and o["id"] != cid for o in self.categories):
            return "There's already a category with that name."
        c["name"] = name
        self.touch("categories")
        return ""

    def delete_category(self, cid):
        """Deletes a category; its snippets move to My Custom Snippets."""
        c = self.category(cid)
        if not c or cid == CUSTOM:
            return 0
        moved = 0
        for s in self.snippets:
            if s["category"] == cid:
                s["category"] = CUSTOM
                moved += 1
        self.categories.remove(c)
        self.touch("categories", "snippets")
        return moved

    def move_all(self, src, dst):
        if not self.category(dst):
            return 0
        n = 0
        for s in self.snippets:
            if s["category"] == src:
                s["category"] = dst
                n += 1
        self.touch("snippets")
        return n

    # Usage --------------------------------------------------------------------------

    def record(self, sid):
        if not self.get(sid):
            return
        u = self.usage
        u["counts"][sid] = u["counts"].get(sid, 0) + 1
        u["last"][sid] = int(time.time())
        u["total"] += 1
        if sid in u["recent"]:
            u["recent"].remove(sid)
        u["recent"].insert(0, sid)
        del u["recent"][10:]
        self.touch("usage")

    def clear_usage(self):
        self.usage = {"counts": {}, "last": {}, "recent": [], "total": 0}
        self.touch("usage")

    # Import / export -------------------------------------------------------------------

    def export_data(self, category_ids=None):
        cats = [c for c in self.categories if category_ids is None or c["id"] in category_ids]
        ids = {c["id"] for c in cats}
        names = {c["id"]: c["name"] for c in self.categories}
        return {"app": "fenn-text-expander", "format": 1, "exported": datetime.now().isoformat(timespec="seconds"),
                "categories": [{"name": c["name"], "enabled": c["enabled"]} for c in cats],
                "snippets": [{"shortcut": s["shortcut"], "name": s["name"], "text": s["text"],
                              "category": names.get(s["category"], "My Custom Snippets"),
                              "description": s["description"], "enabled": s["enabled"], "pinned": s["pinned"]}
                             for s in self.snippets if s["category"] in ids]}

    def parse_import(self, raw):
        """Reads an export (or a plain list of snippets, or {"/short": "text"}) into a
        plan for preview. Nothing changes until apply_import."""
        if isinstance(raw, dict) and isinstance(raw.get("snippets"), list):
            items, cats = raw["snippets"], raw.get("categories") if isinstance(raw.get("categories"), list) else []
        elif isinstance(raw, list):
            items, cats = raw, []
        elif isinstance(raw, dict) and raw and all(isinstance(v, str) for v in raw.values()):
            items, cats = [{"shortcut": k, "text": v} for k, v in raw.items()], []
        else:
            raise ValueError("This file doesn't look like a snippet export.")
        new, conflicts, invalid, seen = [], [], 0, set()
        for it in items[:20000]:
            if not isinstance(it, dict):
                invalid += 1
                continue
            short = clean_shortcut(it.get("shortcut"))
            text = _str(it.get("text"), MAX_TEXT)
            if len(short) < 2 or not text or short.lower() in seen:
                invalid += 1
                continue
            seen.add(short.lower())
            s = {"shortcut": short, "name": _str(it.get("name"), 60) or short, "text": text,
                 "category": _str(it.get("category"), 40) or "My Custom Snippets",
                 "description": _str(it.get("description"), 200),
                 "enabled": _bool(it.get("enabled"), True), "pinned": _bool(it.get("pinned"), False)}
            (conflicts if self.by_shortcut(short) else new).append(s)
        cat_names = [_str(c.get("name"), 40) for c in cats if isinstance(c, dict) and _str(c.get("name"))]
        for s in new + conflicts:
            if s["category"] not in cat_names:
                cat_names.append(s["category"])
        have = {c["name"].lower() for c in self.categories}
        return {"new": new, "conflicts": conflicts, "invalid": invalid,
                "new_categories": [n for n in cat_names if n.lower() not in have]}

    def apply_import(self, plan, mode="skip"):
        """mode: skip (keep yours), replace (overwrite yours) or rename (import as /x2).
        Returns (added, replaced, skipped)."""
        by_name = {c["name"].lower(): c["id"] for c in self.categories}
        for n in plan["new_categories"]:
            if n.lower() not in by_name:
                c, _ = self.add_category(n)
                if c:
                    by_name[n.lower()] = c["id"]
        added = replaced = skipped = 0

        def cat(s):
            return by_name.get(s["category"].lower(), CUSTOM)

        for s in plan["new"]:
            if self.by_shortcut(s["shortcut"]):        # appeared since the preview
                skipped += 1
                continue
            self.save_snippet(dict(s, category=cat(s)))
            added += 1
        for s in plan["conflicts"]:
            mine = self.by_shortcut(s["shortcut"])
            if mode == "replace" and mine:
                mine.update(name=s["name"], text=s["text"], category=cat(s), description=s["description"],
                            enabled=s["enabled"], pinned=s["pinned"])
                replaced += 1
            elif mode == "rename" or not mine:
                self.save_snippet(dict(s, category=cat(s),
                                       shortcut=self.free_shortcut(s["shortcut"]) if mine else s["shortcut"]))
                added += 1
            else:
                skipped += 1
        self.touch("snippets", "categories")
        return added, replaced, skipped
