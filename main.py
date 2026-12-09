"""Text Expander for Fenn: entry point, state and the event router.

Threads: Fenn's helper runs the main loop, which owns all state and drawing.
`expander.Expander` runs the keyboard hook and the typing worker; the worker
reports each expansion back through the helper's inbox as {"type": "expanded"}.
"""

import ctypes
import gc
import glob
import json
import os
import sys
import time
from datetime import datetime

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

try:
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stdin.reconfigure(encoding="utf-8")
except (AttributeError, ValueError):
    pass

import fenn
import quick
import store as st
import views
from expander import Expander, match_case, read_clipboard

IDLE_TRIM_S = 60
FILES = ("main.py", "views.py", "store.py", "expander.py", "quick.py", "fenn.py", "plugin.toml")
MAX_LINES = 60


def trim_memory():
    """Gives memory the process isn't using back to Windows (nothing is lost)."""
    gc.collect()
    try:
        k32 = ctypes.WinDLL("kernel32")
        k32.GetCurrentProcess.restype = ctypes.c_void_p
        k32.K32EmptyWorkingSet.argtypes = [ctypes.c_void_p]
        return bool(k32.K32EmptyWorkingSet(k32.GetCurrentProcess()))
    except (OSError, AttributeError):
        return False


def export_dir():
    return os.path.join(os.path.expanduser("~"), "Documents", "Fenn Text Expander")


class Controller:
    def __init__(self, app, expander=None):
        self.app = app
        self.store = st.Store(app.load, app.save)
        if not self.store.settings["start_on"]:
            self.store.settings["enabled"] = False
        self.expander = expander or Expander(self.resolve, self.on_worker, log=app.log)
        self.view = "home"
        self.query = ""
        self.cat = None
        self.shown = views.ROWS
        self.confirm = None
        self.notice, self.notice_bad = "", False
        self.draft = None
        self.tried_save = False
        self.back_to = "home"
        self.cat_names = {}
        self.new_cat = ""
        self.date_custom = self.time_custom = ""
        self.excl_input = ""
        self.export_sel = set()
        self.last_export = ""
        self.import_path = ""
        self.plan = None
        self.import_mode = "skip"
        self.latest_export = None
        self.sent = {}
        self.paused = False                      # turned off with the hotkey: shown on the notch pill
        self.hotkeys_taken = []
        self.desk = None                         # the hotkey thread, set by main()
        self.last_active, self.trimmed = time.monotonic(), False
        self._stamp = self._files_stamp()
        self._stamp_checked = time.monotonic()
        self.store.flush()

    # The expansion engine --------------------------------------------------------

    def resolve(self, sid, typed=None):
        """Worker thread: the text to type for a snippet, with dates filled in."""
        s = self.store.get(sid)
        if not s or not s["text"]:
            return None
        text = st.fill(s["text"], self.store.settings)
        # Typed exactly as saved (/BR saved, /BR typed) is not a request for capitals.
        return text if typed in (None, s["shortcut"]) else match_case(text, typed)

    def on_worker(self, sid, ok):
        self.app._inbox.put({"type": "expanded", "id": sid, "ok": ok})

    def on_expanded(self, msg):
        if msg.get("ok"):
            self.store.record(msg.get("id"))
            self.draw()

    # Quick search and the pause hotkey ---------------------------------------------

    def find(self, query):
        """Search box thread: snippets that can be typed, the recent ones first."""
        s = self.store
        cats = {x["id"] for x in s.categories if x["enabled"]}
        items = s.search(query)
        if not query.strip():
            recent = s.search("", "recent")
            ids = {x["id"] for x in recent}
            items = recent + [x for x in items if x["id"] not in ids]
        return [(x["id"], x["shortcut"],
                 views.short(st.fill(x["text"], s.settings).replace("{cursor}", "|"), 70), views.cat_colour(x["category"]))
                for x in items if s.active(x, cats)]

    def on_pause(self, _msg=None):
        on = not self.store.settings["enabled"]
        self.on_event({"id": "enabled", "kind": "change", "value": on})
        self.paused = not on
        self.draw()

    def apply(self):
        """Starts, stops or reconfigures the keyboard hook to match the settings."""
        cfg = self.store.settings
        if self.desk:
            self.hotkeys_taken = self.desk.set_keys([n for n in ("search", "pause") if cfg["hotkey_" + n]])
        self.expander.configure(self.store.table(), cfg["triggers"],
                                list(cfg["excluded"]) + list(self._default_excluded()), True)
        if cfg["enabled"]:
            if not self.expander.running:
                self.expander.start()
        elif self.expander.running:
            self.expander.stop()

    @staticmethod
    def _default_excluded():
        import expander
        return expander.DEFAULT_EXCLUDED

    # Helpers ----------------------------------------------------------------------

    def say(self, text, bad=False):
        self.notice, self.notice_bad = text, bad

    def go(self, view):
        self.view = view
        self.confirm = None
        self.say("")
        if view == "import":
            self.latest_export = self._latest_export()
        if view == "categories":
            self.cat_names = {}

    def open_editor(self, s=None):
        if s:
            self.draft = {"id": s["id"], "name": s["name"], "shortcut": s["shortcut"],
                          "lines": s["text"].split("\n")[:MAX_LINES] or [""], "category": s["category"],
                          "description": s["description"], "enabled": s["enabled"], "pinned": s["pinned"],
                          "personal": s["personal"]}
        else:
            cat = self.cat if self.store.category(self.cat) else st.CUSTOM
            self.draft = {"id": None, "name": "", "shortcut": "/", "lines": [""], "category": cat,
                          "description": "", "enabled": True, "pinned": False, "personal": False}
        self.tried_save = False
        self.back_to = self.view if self.view != "edit" else "home"
        self.go("edit")

    def _latest_export(self):
        files = glob.glob(os.path.join(export_dir(), "*.json"))
        if not files:
            return None
        f = max(files, key=os.path.getmtime)
        return f, datetime.fromtimestamp(os.path.getmtime(f)).strftime("%d %b, %H:%M")

    # Events -------------------------------------------------------------------------

    def on_event(self, e):
        eid = str(e.get("id", ""))
        kind = e.get("kind")
        val = e.get("value")
        head, _, arg = eid.partition(":")
        quiet = False                 # True: state changed but nothing on screen needs redrawing
        s = self.store
        handler = getattr(self, "ev_" + head.replace("-", "_"), None)
        if handler:
            quiet = bool(handler(arg, kind, val))
        else:
            return
        changed = bool(s.dirty - {"usage"})
        rebuild = bool(s.dirty & {"snippets", "categories", "settings"})
        if changed:
            s.flush()
        if rebuild:
            self.apply()
        if not quiet:
            self.draw()

    # Navigation and the dashboard
    def ev_go(self, arg, kind, val):
        if arg in ("home", "categories", "settings", "import", "export"):
            if arg == "home":
                self.shown = views.ROWS
            self.go(arg)

    def ev_q(self, arg, kind, val):
        self.query = str(val or "")[:80]
        self.shown = views.ROWS

    def ev_cat(self, arg, kind, val):
        _, keys = views.category_tabs(self)
        i = val.get("index", 0) if isinstance(val, dict) else 0
        self.cat = keys[i] if 0 <= i < len(keys) else None
        self.shown = views.ROWS
        self.confirm = None

    def ev_more(self, arg, kind, val):
        self.shown += views.ROWS

    def ev_new(self, arg, kind, val):
        self.open_editor()

    def ev_enabled(self, arg, kind, val):
        on = bool(val) if isinstance(val, bool) else not self.store.settings["enabled"]
        self.store.settings["enabled"] = on
        self.store.touch("settings")
        self.say("")

    def ev_on(self, arg, kind, val):
        if isinstance(val, bool):
            self.store.set_flag(arg, "enabled", val)

    def ev_pin(self, arg, kind, val):
        if kind not in (None, "click"):
            return True
        s = self.store.get(arg)
        if s:
            self.store.set_flag(arg, "pinned", not s["pinned"])

    def ev_edit(self, arg, kind, val):
        s = self.store.get(arg)
        if s:
            self.open_editor(s)

    def ev_del(self, arg, kind, val):
        self.confirm = f"del:{arg}"

    def ev_delno(self, arg, kind, val):
        self.confirm = None

    def ev_delyes(self, arg, kind, val):
        s = self.store.delete(arg)
        self.confirm = None
        if s:
            self.say(f"Deleted {s['shortcut']}.")
        if self.view == "edit":
            self.go(self.back_to)
            self.say(f"Deleted {s['shortcut']}." if s else "")

    # Editor
    def ev_f(self, arg, kind, val):
        d = self.draft
        if not d:
            return True
        if arg in ("name", "shortcut", "description"):
            d[arg] = str(val or "")[:200 if arg == "description" else 60]
            return kind != "submit"            # typing: no redraw needed; Enter: show validation
        if arg in ("enabled", "pinned") and isinstance(val, bool):
            d[arg] = val

    def ev_ln(self, arg, kind, val):
        d = self.draft
        try:
            i = int(arg)
        except ValueError:
            return True
        if not d or not 0 <= i < len(d["lines"]):
            return True
        if kind == "submit":
            if len(d["lines"]) < MAX_LINES:
                d["lines"].insert(i + 1, "")
            return False
        d["lines"][i] = str(val or "")[:2000]
        return True

    def ev_lnadd(self, arg, kind, val):
        if self.draft and len(self.draft["lines"]) < MAX_LINES:
            self.draft["lines"].append("")

    def ev_lndel(self, arg, kind, val):
        d = self.draft
        if d and len(d["lines"]) > 1 and arg.isdigit() and int(arg) < len(d["lines"]):
            d["lines"].pop(int(arg))

    def ev_tok(self, arg, kind, val):
        if self.draft and arg in ("date", "time", "datetime", "cursor", "clipboard", "ask"):
            ln = self.draft["lines"]
            if arg == "cursor" and any("{cursor}" in x for x in ln):
                return                                     # one caret position per snippet
            ln[-1] = (ln[-1] + (" " if ln[-1] and not ln[-1].endswith(" ") else "") + "{" + ("ask:Name" if arg == "ask" else arg) + "}")

    def ev_dcat(self, arg, kind, val):
        i = val.get("index", 0) if isinstance(val, dict) else 0
        if self.draft and 0 <= i < len(self.store.categories):
            self.draft["category"] = self.store.categories[i]["id"]

    def ev_save(self, arg, kind, val):
        d = self.draft
        if not d:
            return
        data = dict(d, text="\n".join(d["lines"]).strip("\n"))
        data["shortcut"] = d["shortcut"].strip()
        err = self.store.validate(data, d["id"])
        if err:
            self.tried_save = True
            return
        snip = self.store.save_snippet(data, d["id"])
        self.go(self.back_to)
        self.say(f"Saved {snip['shortcut']}.")

    def ev_cancel(self, arg, kind, val):
        self.go(self.back_to)

    def ev_dup(self, arg, kind, val):
        if self.draft and self.draft["id"]:
            copy = self.store.duplicate(self.draft["id"])
            if copy:
                self.open_editor(copy)
                self.say(f"Duplicated as {copy['shortcut']}. Change the shortcut if you like, then Save.")

    # Categories
    def ev_cname(self, arg, kind, val):
        c = self.store.category(arg)
        if not c:
            return True
        before = self.cat_names.get(arg, c["name"]) != c["name"]
        self.cat_names[arg] = str(val or "")[:40]
        if kind == "submit":
            return self.ev_cren(arg, kind, val)
        return before == (self.cat_names[arg] != c["name"])     # redraw only to show or hide Rename

    def ev_cren(self, arg, kind, val):
        name = self.cat_names.get(arg)
        if name is None:
            return
        err = self.store.rename_category(arg, name)
        if err:
            self.say(err, True)
        else:
            self.cat_names.pop(arg, None)
            self.say(f"Renamed to {name.strip()}.")

    def ev_cundo(self, arg, kind, val):
        self.cat_names.pop(arg, None)

    def ev_cen(self, arg, kind, val):
        c = self.store.category(arg)
        if c and isinstance(val, bool):
            c["enabled"] = val
            self.store.touch("categories")

    def ev_cdel(self, arg, kind, val):
        self.confirm = f"cdel:{arg}"

    def ev_cdelno(self, arg, kind, val):
        self.confirm = None

    def ev_cdelyes(self, arg, kind, val):
        c = self.store.category(arg)
        moved = self.store.delete_category(arg)
        self.confirm = None
        if c:
            if self.cat == arg:
                self.cat = None
            self.say(f"Deleted “{c['name']}”" + (f"; {moved} snippets moved to My Custom Snippets." if moved else "."))

    def ev_cview(self, arg, kind, val):
        if self.store.category(arg):
            self.cat, self.query, self.shown = arg, "", views.ROWS
            self.go("home")

    def ev_cnew(self, arg, kind, val):
        self.new_cat = str(val or "")[:40]
        if kind == "submit":
            return self.ev_cadd(arg, kind, val)
        return True

    def ev_cadd(self, arg, kind, val):
        c, err = self.store.add_category(self.new_cat)
        if err:
            self.say(err, True)
        else:
            self.new_cat = ""
            self.say(f"Added “{c['name']}”.")

    # Settings
    def ev_start_on(self, arg, kind, val):
        if isinstance(val, bool):
            self.store.settings["start_on"] = val
            self.store.touch("settings")

    def ev_hotkey(self, arg, kind, val):
        if arg in ("search", "pause") and isinstance(val, bool):
            self.store.settings["hotkey_" + arg] = val
            self.store.touch("settings")
            self.apply()

    def ev_trig(self, arg, kind, val):
        cfg = self.store.settings
        if arg not in st.TRIGGERS or not isinstance(val, bool):
            return
        t = set(cfg["triggers"])
        t.add(arg) if val else t.discard(arg)
        if not t:
            self.say("Keep at least one key to expand with.", True)
            return
        cfg["triggers"] = [x for x in st.TRIGGERS if x in t]
        self.store.touch("settings")
        self.say("")

    def _set_format(self, kind, fmt):
        err = st.check_format(fmt)
        if err:
            self.say(err, True)
            return
        self.store.settings[kind + "_format"] = fmt.strip()
        self.store.touch("settings")
        self.say(f"{kind.capitalize()} format: {st.now_text(kind, fmt.strip())}")

    def ev_df(self, arg, kind, val):
        i = val.get("index", 0) if isinstance(val, dict) else 0
        if i < len(st.DATE_FORMATS):
            self._set_format("date", st.DATE_FORMATS[i])
        else:
            self.date_custom = self.date_custom or self.store.settings["date_format"]

    def ev_tf(self, arg, kind, val):
        i = val.get("index", 0) if isinstance(val, dict) else 0
        if i < len(st.TIME_FORMATS):
            self._set_format("time", st.TIME_FORMATS[i])
        else:
            self.time_custom = self.time_custom or self.store.settings["time_format"]

    def ev_dfc(self, arg, kind, val):
        self.date_custom = str(val or "")[:60]
        if kind == "submit":
            self._set_format("date", self.date_custom)
            return
        return True

    def ev_tfc(self, arg, kind, val):
        self.time_custom = str(val or "")[:60]
        if kind == "submit":
            self._set_format("time", self.time_custom)
            return
        return True

    def ev_dfset(self, arg, kind, val):
        self._set_format("date", self.date_custom)

    def ev_tfset(self, arg, kind, val):
        self._set_format("time", self.time_custom)

    def ev_exin(self, arg, kind, val):
        self.excl_input = str(val or "")[:80]
        if kind == "submit":
            return self.ev_exadd(arg, kind, val)
        return True

    def ev_exadd(self, arg, kind, val):
        name = os.path.basename(self.excl_input.strip().strip('"')).lower()
        if not name:
            self.say("Enter a program's file name, for example code.exe.", True)
            return
        if not name.endswith(".exe"):
            name += ".exe"
        ex = self.store.settings["excluded"]
        if name not in ex:
            ex.append(name)
            self.store.touch("settings")
        self.excl_input = ""
        self.say(f"Nothing expands in {name} now.")

    def ev_exdel(self, arg, kind, val):
        ex = self.store.settings["excluded"]
        if arg.isdigit() and int(arg) < len(ex):
            ex.pop(int(arg))
            self.store.touch("settings")

    def ev_restore(self, arg, kind, val):
        n = self.store.restore_builtins()
        self.say(f"Restored {n} built-in snippets." if n else "All built-in snippets are already there.")

    def ev_reset(self, arg, kind, val):
        self.confirm = "reset"

    def ev_resetno(self, arg, kind, val):
        self.confirm = None

    def ev_resetyes(self, arg, kind, val):
        n = self.store.restore_builtins(reset=True)
        self.confirm = None
        self.say(f"Reset {n} built-in snippets." if n else "Built-in snippets were already original.")

    def ev_clear(self, arg, kind, val):
        self.confirm = "clear"

    def ev_clearno(self, arg, kind, val):
        self.confirm = None

    def ev_clearyes(self, arg, kind, val):
        self.store.clear_usage()
        self.store.flush()
        self.confirm = None
        self.say("Usage history cleared.")

    # Export
    def ev_xsel(self, arg, kind, val):
        if arg:
            if isinstance(val, bool):
                self.export_sel.add(arg) if val else self.export_sel.discard(arg)
            return
        if not self.export_sel:
            self.say("Pick at least one category first.", True)
            return
        self._export(set(self.export_sel))

    def ev_xall(self, arg, kind, val):
        self._export(None)

    def _export(self, cats):
        data = self.store.export_data(cats)
        folder = export_dir()
        try:
            os.makedirs(folder, exist_ok=True)
            path = os.path.join(folder, datetime.now().strftime("snippets-%Y%m%d-%H%M%S.json"))
            with open(path, "w", encoding="utf-8") as f:
                json.dump(data, f, ensure_ascii=False, indent=1)
        except OSError as e:
            self.say(f"Couldn't save the file: {e.strerror or e}", True)
            return
        self.last_export = path
        self.say(f"Exported {len(data['snippets'])} snippets.")

    def ev_xopen(self, arg, kind, val):
        if self.last_export:
            self.app.open(os.path.dirname(self.last_export))
        return True

    # Import
    def ev_ipath(self, arg, kind, val):
        self.import_path = str(val or "")[:400]
        if kind == "submit":
            return self.ev_ipreview(arg, kind, val)
        return True

    def ev_ilatest(self, arg, kind, val):
        if self.latest_export:
            self.import_path = self.latest_export[0]
            return self.ev_ipreview(arg, kind, val)

    def ev_ipreview(self, arg, kind, val):
        path = self.import_path.strip().strip('"').strip("'")
        self.plan = None
        if not path:
            self.say("Paste the path of a .json file first.", True)
            return
        try:
            if os.path.getsize(path) > 20 * 1024 * 1024:
                raise ValueError("That file is larger than 20 MB.")
            with open(path, encoding="utf-8-sig") as f:
                raw = json.load(f)
            self.plan = self.store.parse_import(raw)
            self.import_mode = "skip"
            self.say("")
        except OSError as e:
            self.say(f"Couldn't open the file: {e.strerror or e}", True)
        except ValueError as e:
            msg = str(e) if "snippet export" in str(e) or "20 MB" in str(e) else "That file isn't valid JSON."
            self.say(msg, True)

    def ev_imode(self, arg, kind, val):
        i = val.get("index", 0) if isinstance(val, dict) else 0
        self.import_mode = ["skip", "replace", "rename"][i if 0 <= i < 3 else 0]

    def ev_igo(self, arg, kind, val):
        if not self.plan:
            return
        added, replaced, skipped = self.store.apply_import(self.plan, self.import_mode)
        self.plan = None
        parts = [f"added {added}"] + ([f"replaced {replaced}"] if replaced else []) + ([f"skipped {skipped}"] if skipped else [])
        self.say("Import done: " + ", ".join(parts) + ".")

    def ev_icancel(self, arg, kind, val):
        self.plan = None
        self.say("")

    def ev_inone(self, arg, kind, val):
        return True

    # Drawing ------------------------------------------------------------------------

    def _send(self, surface, message):
        raw = json.dumps(message, sort_keys=True, ensure_ascii=False)
        if self.sent.get(surface) == raw:
            return
        self.sent[surface] = raw
        fenn.emit(message)

    def draw(self):
        self.last_active, self.trimmed = time.monotonic(), False
        self._send("tile", {"type": "tile", "view": views.tile(self)})
        self.paused = self.paused and not self.store.settings["enabled"]      # the switch also ends a pause
        self._send("badge", {"type": "badge", "badge": {"kind": "glyph", "icon": "pause-circle"} if self.paused else None})
        if not self.app.page_open:
            if "page" not in self.sent:
                self._send("page", {"type": "page", "view": fenn.text(" "), "actions": views.PAGE_ACTIONS})
            return
        builder = {"home": views.home, "edit": views.editor, "categories": views.categories,
                   "settings": views.settings, "export": views.export, "import": views.import_page}
        if self.view == "edit" and not self.draft:
            self.view = "home"
        self._send("page", {"type": "page", "view": builder[self.view](self), "actions": views.PAGE_ACTIONS})

    def on_page_close(self, _msg):
        # Back to the list next time, and no half-finished confirmations.
        if self.view not in ("edit", "import"):
            self.view = "home"
        self.confirm = None
        self.say("")

    # Timers -------------------------------------------------------------------------

    def tick(self):
        if self.files_changed():
            return self.restart_for_update()
        if self.store.dirty:
            self.store.flush()
        if self.store.settings["enabled"] and not self.expander.running and not self.expander.error:
            self.apply()
            self.draw()
        if not self.trimmed and time.monotonic() - self.last_active >= IDLE_TRIM_S:
            self.trimmed = True
            trim_memory()

    def _files_stamp(self):
        stamp = 0.0
        for name in FILES:
            try:
                stamp = max(stamp, os.path.getmtime(os.path.join(_HERE, name)))
            except OSError:
                pass
        return stamp

    def files_changed(self):
        now = time.monotonic()
        if now - self._stamp_checked < 3:
            return False
        self._stamp_checked = now
        return self._files_stamp() > self._stamp

    def restart_for_update(self):
        self.app.log("Text Expander: files updated, restarting to load them")
        self.shutdown()
        self.app.stop()

    def shutdown(self, _msg=None):
        self.store.flush()
        self.expander.shutdown()


def main():
    app = fenn.Plugin()
    c = Controller(app)
    app.on_message("event")(c.on_event)
    app.on_message("expanded")(c.on_expanded)
    app.on_message("pause")(c.on_pause)
    app.on_message("page_open")(lambda m: c.draw())
    app.on_message("page_close")(c.on_page_close)
    app.on_message("theme")(lambda m: c.draw())
    app.on_message("layout")(lambda m: c.draw())
    app.on_message("hello")(lambda m: c.draw())
    app.on_message("hotkey")(lambda m: app.show())
    app.on_message("shutdown")(c.shutdown)
    app.every(1.0, c.tick)
    desk = quick.Desk(c.find, lambda: app._inbox.put({"type": "pause"}), c.expander.insert, log=app.log, paste=read_clipboard)
    c.expander.ask = desk.ask
    desk.start()
    c.desk = desk                                # apply() registers the switched-on hotkeys
    c.apply()
    c.draw()
    if c.expander.error:
        app.log(f"Text Expander: {c.expander.error}", "error")
    app.run()
    desk.stop()
    c.shutdown()


if __name__ == "__main__":
    main()
