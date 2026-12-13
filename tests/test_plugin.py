"""Tests for Text Expander. Run with the Python that ships with Fenn:

    & "$env:LOCALAPPDATA\\fenn\\runtimes\\python\\python.exe" -m unittest discover -s tests -v

They never install a keyboard hook or type anything: the matcher, the
keystroke builder, the store, every screen and the event router are tested
directly, with a fake expander.
"""

import json
import os
import queue
import shutil
import sys
import tempfile
import time
import tomllib
import unittest
from datetime import datetime
from unittest import mock

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)

import expander
import quick   # noqa: E402
import fenn       # noqa: E402
import main       # noqa: E402
import store as st  # noqa: E402
import views      # noqa: E402

ALLOWED_KEYS = {"id", "name", "icon", "size", "run", "mode", "page_size", "hotkey", "description",
                "author", "version", "accepts_files", "interval", "taskbar"}
JUSTIFY = {None, "start", "center", "end"}


class FakeApp:
    def __init__(self, folder):
        self.data_dir = folder
        self.page_open = True
        self.tile_width, self.tile_height = 260, 104
        self._inbox = queue.Queue()
        self.opened, self.logs = [], []

    def load(self, name, default=None):
        try:
            with open(os.path.join(self.data_dir, name + ".json"), encoding="utf-8") as f:
                return json.load(f)
        except (OSError, ValueError):
            return default

    def save(self, name, value):
        with open(os.path.join(self.data_dir, name + ".json"), "w", encoding="utf-8") as f:
            json.dump(value, f, ensure_ascii=False)

    def open(self, target):
        self.opened.append(target)

    def log(self, message, level="info"):
        self.logs.append(message)

    def show(self):
        pass

    def stop(self):
        pass


class FakeExpander:
    def __init__(self):
        self.running = False
        self.error = None
        self.config = None
        self.starts = self.stops = 0

    def configure(self, table, triggers, excluded, check_password):
        self.config = (dict(table), list(triggers), list(excluded), check_password)

    def start(self):
        self.running = True
        self.starts += 1
        return True

    def stop(self):
        self.running = False
        self.stops += 1

    def shutdown(self):
        self.stop()


class Base(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="tx-test-")
        self.app = FakeApp(self.dir)
        self.sent = []
        self._emit = mock.patch.object(fenn, "emit", side_effect=self.sent.append)
        self._emit.start()

    def tearDown(self):
        self._emit.stop()
        shutil.rmtree(self.dir, ignore_errors=True)

    def store(self):
        return st.Store(self.app.load, self.app.save)

    def controller(self):
        c = main.Controller(self.app, FakeExpander())
        c.apply()
        return c

    def ev(self, c, id, kind="click", value=None):
        c.on_event({"type": "event", "id": id, "kind": kind, "value": value})

    def page(self):
        pages = [m for m in self.sent if m.get("type") == "page"]
        return pages[-1]["view"] if pages else None


def walk(node, path="root"):
    """Checks a view tree against Fenn's renderer rules; returns every node."""
    out = [node]
    t = node.get("type")
    assert t, f"{path}: node without a type"
    assert node.get("justify") in JUSTIFY, f"{path}: bad justify {node.get('justify')}"
    if t == "text_input":
        assert isinstance(node.get("width"), int) and node["width"] > 0, f"{path}: text_input needs a width"
        assert len(node["id"]) <= 80
    if t == "text":
        assert isinstance(node.get("text"), str), f"{path}: text must be a string"
    for i, ch in enumerate(node.get("children", []) or []):
        if t in ("column", "card") and ch.get("type") == "row":
            assert any(k.get("type") == "spacer" for k in ch.get("children", [])), f"{path}/{i}: row needs a spacer"
        out += walk(ch, f"{path}/{i}:{ch.get('type')}")
    return out


def ids(view):
    return {n.get("id") for n in walk(view) if n.get("id")}


# Manifest and package -------------------------------------------------------------------

class Package(unittest.TestCase):
    def test_manifest(self):
        with open(os.path.join(ROOT, "plugin.toml"), "rb") as f:
            m = tomllib.load(f)
        self.assertLessEqual(set(m), ALLOWED_KEYS)
        for k in ("id", "name", "run", "size", "mode"):
            self.assertIn(k, m)
        self.assertEqual(m["run"], ["./fenn-text-expander.exe"])
        self.assertEqual(m["mode"], "live")

    def test_small(self):
        size = sum(os.path.getsize(os.path.join(ROOT, f)) for f in main.FILES)
        self.assertLess(size, 3 * 1024 * 1024)
        self.assertLess(size, 200 * 1024)

    def test_no_network_code(self):
        for f in main.FILES:
            if f.endswith(".py") and f != "fenn.py":
                src = open(os.path.join(ROOT, f), encoding="utf-8").read()
                for bad in ("urllib", "http.client", "socket", "requests"):
                    self.assertNotIn("import " + bad, src, f)


# Built-in snippets ------------------------------------------------------------------------

class Defaults(Base):
    SPEC = {
        "/hello", "/hi", "/thanks", "/welcome", "/sorry", "/brb", "/omw", "/np",
        "/email", "/phone", "/address", "/sign", "/regards", "/followup", "/invoice", "/payment", "/meeting",
        "/console", "/arrow", "/fn", "/todo", "/fixme", "/gitstatus", "/gitpull", "/npmdev",
        "/copy", "/reg", "/tm", "/check", "/cross", "/arrowright", "/degree", "/rupee", "/bullet",
        "/date", "/time", "/datetime",
    }

    def test_every_spec_shortcut(self):
        s = self.store()
        self.assertEqual({x["shortcut"] for x in s.snippets}, self.SPEC)
        self.assertEqual(len({x["id"] for x in s.snippets}), len(s.snippets))

    def test_exact_texts(self):
        s = self.store()
        want = {"/console": "console.log()", "/arrow": "=>", "/fn": "function () {}", "/todo": "// TODO:",
                "/fixme": "// FIXME:", "/npmdev": "npm run dev", "/gitstatus": "git status", "/gitpull": "git pull",
                "/copy": "\u00a9", "/reg": "\u00ae", "/tm": "\u2122", "/check": "\u2713", "/cross": "\u2715",
                "/arrowright": "\u2192", "/degree": "\u00b0", "/rupee": "\u20b9", "/bullet": "\u2022"}
        for k, v in want.items():
            self.assertEqual(s.by_shortcut(k)["text"], v, k)

    def test_personal_details_never_faked(self):
        s = self.store()
        for k in ("/email", "/phone", "/address", "/sign"):
            x = s.by_shortcut(k)
            self.assertEqual(x["text"], "", k)
            self.assertTrue(x["personal"])
            self.assertNotIn(k, s.table())          # not set yet: typing it does nothing

    def test_five_categories(self):
        s = self.store()
        self.assertEqual([c["name"] for c in s.categories],
                         ["Everyday Communication", "Business & Professional", "Developer",
                          "Special Characters", "My Custom Snippets"])
        for x in s.snippets:
            self.assertIsNotNone(s.category(x["category"]))

    def test_saved_on_first_run(self):
        main.Controller(self.app, FakeExpander())
        for name in ("snippets", "categories", "settings", "usage"):
            self.assertTrue(os.path.exists(os.path.join(self.dir, name + ".json")), name)

    def test_corrupt_files_fall_back(self):
        for name in ("snippets", "categories", "settings", "usage"):
            with open(os.path.join(self.dir, name + ".json"), "w") as f:
                f.write("{not json")
        s = self.store()
        self.assertEqual(len(s.snippets), len(st.DEFAULT_SNIPPETS))
        self.assertEqual(s.settings["triggers"], ["space"])

    def test_hand_edited_values_checked(self):
        self.app.save("settings", {"enabled": "yes", "triggers": ["bogus"], "date_format": "nope",
                                   "excluded": ["Code.EXE", 5, ""]})
        self.app.save("snippets", [{"shortcut": "/a b", "text": "x"}, {"id": 3, "shortcut": "", "text": "y"},
                                   {"shortcut": "/ok", "text": "fine", "category": "missing"}, "junk"])
        s = self.store()
        self.assertTrue(s.settings["enabled"])
        self.assertEqual(s.settings["triggers"], ["space"])
        self.assertEqual(s.settings["date_format"], st.DATE_FORMATS[0])
        self.assertEqual(s.settings["excluded"], ["code.exe"])
        self.assertEqual(sorted(x["shortcut"] for x in s.snippets), ["/ab", "/ok"])
        self.assertEqual(s.by_shortcut("/ok")["category"], st.CUSTOM)


# The typing buffer -------------------------------------------------------------------------

class MatcherTests(unittest.TestCase):
    def setUp(self):
        self.m = expander.Matcher()
        self.m.load({"/hi": "a", "/arrow": "b", "/arrowright": "c", "brb": "d"})

    def typed(self, text):
        self.m.reset()
        for ch in text:
            self.m.feed(ch)
        return self.m.match()

    def test_at_start_and_after_boundary(self):
        self.assertEqual(self.typed("/hi"), ("/hi", "a"))
        self.assertEqual(self.typed("hello /hi"), ("/hi", "a"))
        self.assertEqual(self.typed("(brb"), ("brb", "d"))
        self.assertEqual(self.typed("line\nbrb"), ("brb", "d"))

    def test_not_inside_a_word(self):
        self.assertIsNone(self.typed("x/hi"))
        self.assertIsNone(self.typed("abrb"))
        self.assertIsNone(self.typed("/hix"))
        self.assertIsNone(self.typed("http://example.com/hi"))

    def test_case_insensitive(self):
        self.assertEqual(self.typed("/HI"), ("/hi", "a"))

    def test_longest_shortcut_wins(self):
        self.assertEqual(self.typed("/arrowright"), ("/arrowright", "c"))
        self.assertEqual(self.typed("/arrow"), ("/arrow", "b"))

    def test_backspace(self):
        self.m.reset()
        for ch in "/hx":
            self.m.feed(ch)
        self.m.back()
        self.m.feed("i")
        self.assertEqual(self.m.match(), ("/hi", "a"))

    def test_buffer_bounded(self):
        self.m.reset()
        for ch in "a" * 5000:
            self.m.feed(ch)
        self.assertLessEqual(len(self.m.buf), len("/arrowright") + 1)

    def test_long_word_then_backspace_is_not_a_word_start(self):
        self.m.reset()
        for ch in "verylongwordxx/hi":
            self.m.feed(ch)
        self.assertIsNone(self.m.match())
        self.m.load({"/hi": "a"})                 # keep = 4
        for ch in "abcdef":
            self.m.feed(ch)
        for _ in range(4):
            self.m.back()
        for ch in "/hi":
            self.m.feed(ch)
        self.assertIsNone(self.m.match())         # "abcdef" -> back to unknown text before /hi

    def test_trigger_leaves_a_boundary(self):
        self.typed("/hi")
        self.m.reset(boundary=True)
        for ch in "/hi":
            self.m.feed(ch)
        self.assertEqual(self.m.match(), ("/hi", "a"))

    def test_backspace_over_the_space_is_not_a_word_start(self):
        self.typed("hello")
        self.m.reset(boundary=True)               # Space
        self.m.back()                             # Backspace: the caret is right after "hello" again
        for ch in "/hi":
            self.m.feed(ch)
        self.assertIsNone(self.m.match())         # "hello/hi"
        self.m.feed(" ")
        for ch in "/hi":
            self.m.feed(ch)
        self.assertEqual(self.m.match(), ("/hi", "a"))

    def test_empty_table(self):
        self.m.load({})
        self.assertIsNone(self.typed("/hi"))


class KeystrokeTests(unittest.TestCase):
    def test_backspaces_then_unicode(self):
        ev = expander.keystrokes("\u00e9\u2713", backspaces=3)
        self.assertEqual(len(ev), 3 * 2 + 2 * 2)
        self.assertTrue(all(e.u.ki.dwExtraInfo == expander.MARK for e in ev))
        self.assertEqual([e.u.ki.wVk for e in ev[:6]], [expander.VK_BACK] * 6)
        self.assertEqual(ev[6].u.ki.wScan, 0xE9)
        self.assertEqual(ev[6].u.ki.dwFlags, expander.KEYEVENTF_UNICODE)
        self.assertEqual(ev[7].u.ki.dwFlags, expander.KEYEVENTF_UNICODE | expander.KEYEVENTF_KEYUP)

    def test_new_line_is_shift_enter(self):
        ev = expander.keystrokes("a\r\nb")
        vks = [(e.u.ki.wVk, e.u.ki.dwFlags) for e in ev[2:6]]
        self.assertEqual(vks, [(expander.VK_SHIFT, 0), (expander.VK_RETURN, 0),
                               (expander.VK_RETURN, expander.KEYEVENTF_KEYUP), (expander.VK_SHIFT, expander.KEYEVENTF_KEYUP)])
        self.assertEqual(len(ev), 2 + 4 + 2)

    def test_emoji_is_a_surrogate_pair(self):
        ev = expander.keystrokes("\U0001F600")
        self.assertEqual([e.u.ki.wScan for e in ev[::2]], [0xD83D, 0xDE00])

    def test_input_struct_size(self):
        import ctypes
        self.assertEqual(ctypes.sizeof(expander.INPUT), 40 if ctypes.sizeof(ctypes.c_void_p) == 8 else 28)


class CaseCursorUndo(unittest.TestCase):
    def test_match_case(self):
        mc = expander.match_case
        self.assertEqual(mc("thank you so much!", "/thanks"), "thank you so much!")
        self.assertEqual(mc("thank you so much!", "/Thanks"), "Thank you so much!")
        self.assertEqual(mc("Hi there!", "/HI"), "HI THERE!")
        self.assertEqual(mc("x", "/X"), "X")                              # one letter: a capital, not "all caps"
        self.assertEqual(mc("✓", "/Check"), "✓")                # no letters to change
        self.assertEqual(mc("{cursor}dear", "/Dr"), "{cursor}Dear")      # the marker itself is never touched
        self.assertEqual(mc("a {cursor} b", "/AB"), "A {cursor} B")

    def test_plan(self):
        self.assertEqual(expander.plan("Hi there!", "space"), ("Hi there! ", 0))
        self.assertEqual(expander.plan("Hi there!", "enter"), ("Hi there!", 0))
        self.assertEqual(expander.plan("Dear {cursor},\nRegards", "space"), ("Dear ,\nRegards", 9))
        self.assertEqual(expander.plan("({cursor}){cursor}", "tab"), ("()", 1))   # only the first counts

    def worker(self, x, *jobs):
        """Runs the typing worker over `jobs` with Windows mocked; returns what it sent."""
        sent = []
        x.check_password = False
        with mock.patch.object(expander.user32, "GetForegroundWindow", return_value=7), \
             mock.patch.object(expander, "_down", return_value=False), \
             mock.patch.object(expander.time, "sleep"), \
             mock.patch.object(expander, "send", side_effect=lambda ev, **k: sent.append(ev) or len(ev)):
            for job in jobs + (None,):
                x._jobs.put(job)
            x._work()
        return sent

    def test_worker_sets_and_runs_undo(self):
        done = []
        x = expander.Expander(lambda i, typed: "Dear {cursor},\nRegards", lambda i, ok: done.append(ok))
        self.worker(x, ("expand", ("/dr", "a"), "/Dr", "space", 7, 0))
        self.assertEqual(done, [True])
        self.assertEqual(x._undo, (7, "/Dr", 5, 9))                         # "Dear " | ",\nRegards"
        sent = self.worker(x, ("undo", x._undo))
        self.assertEqual([e.u.ki.wVk for e in sent[0]], [expander.VK_DELETE] * 18 + [expander.VK_BACK] * 10)
        self.assertEqual([e.u.ki.wScan for e in sent[1][::2]], [ord(c) for c in "/Dr"])

    def test_no_undo_if_a_key_came_while_typing(self):
        x = expander.Expander(lambda i, typed: "Hi", lambda i, ok: None)
        x._seen = 3                                                         # the job was queued at 2
        self.worker(x, ("expand", ("/hi", "a"), "/hi", "space", 7, 2))
        self.assertIsNone(x._undo)

    def test_taps(self):
        ev = expander.taps(expander.VK_LEFT, 2)
        self.assertEqual(len(ev), 4)
        self.assertEqual(ev[0].u.ki.dwFlags, expander.KEYEVENTF_EXTENDEDKEY)
        self.assertEqual(ev[1].u.ki.dwFlags, expander.KEYEVENTF_EXTENDEDKEY | expander.KEYEVENTF_KEYUP)
        self.assertEqual(ev[0].u.ki.wScan, 0x4B)
        self.assertEqual(expander.taps(expander.VK_BACK, 1)[0].u.ki.dwFlags, 0)

    def test_backspace_after_expansion_undoes_it(self):
        x = expander.Expander(lambda i, typed: None, lambda i, ok: None)
        x.matcher.load({"/hi": "a"})
        x._fg, x._fg_ok = 7, True
        with mock.patch.object(expander.user32, "GetForegroundWindow", return_value=7), \
             mock.patch.object(expander, "_down", return_value=False):
            x._undo = (7, "/Hi", 10, 0)
            self.assertTrue(x._key(expander.VK_BACK, 0x0E))                 # swallowed and queued
            self.assertEqual(x._jobs.get_nowait(), ("undo", (7, "/Hi", 10, 0)))
            self.assertTrue(x._jobs.empty())
            for ch in "/hi":                                                # typed right after the restored /Hi
                x._key(expander.VK_PACKET, ord(ch))
            self.assertIsNone(x.matcher.match())                            # "/Hi/hi" is not a word start
            x.matcher.reset()
            self.assertFalse(x._key(expander.VK_BACK, 0x0E))                # a second one is an ordinary Backspace
            x._undo = (7, "/hi", 10, 0)
            x._key(expander.VK_PACKET, ord("a"))                            # any other key first: no undo
            self.assertFalse(x._key(expander.VK_BACK, 0x0E))
            x._undo = (8, "/hi", 10, 0)                                     # another window: no undo
            self.assertFalse(x._key(expander.VK_BACK, 0x0E))


class NewTokensAndSearch(unittest.TestCase):
    def test_date_math(self):
        settings = {"date_format": "%d/%m/%Y", "time_format": "%H:%M"}
        when = datetime(2026, 12, 28, 9, 30)
        self.assertEqual(st.fill("{date+7}", settings, when), "04/01/2027")
        self.assertEqual(st.fill("{date-1}", settings, when), "27/12/2026")
        self.assertEqual(st.fill("{date+2w:%d %b}", settings, when), "11 Jan")
        self.assertEqual(st.fill("{datetime+1}", settings, when), "29/12/2026 09:30")
        self.assertEqual(st.fill("{date}", settings, when), "28/12/2026")
        self.assertEqual(st.fill("{date+99999}", settings, when), "{date+99999}")     # not a token
        self.assertEqual(st.fill("{clipboard}", settings, when), "{clipboard}")       # filled when typed, never in previews

    def test_clipboard_is_typed_as_it_is(self):
        self.assertEqual(expander.plan("See {clipboard}.", "space", "a {cursor} b"), ("See a {cursor} b. ", 0))
        self.assertEqual(expander.plan("{clipboard}: {cursor}!", "space", "x"), ("x: !", 1))
        self.assertEqual(expander.match_case("{clipboard} ok", "/Ok"), "{clipboard} Ok")
        self.assertEqual(expander.match_case("see {clipboard}", "/SEE"), "SEE {clipboard}")

    def test_picker(self):
        data = [("a", "/hi", "Hi there!", "#4EA8FF"), ("b", "/brb", "Be right back.", "#4EA8FF")]
        p = quick.Picker(lambda q: [x for x in data if q in x[1]])
        self.assertEqual(p.chosen(), "a")
        p.key(quick.VK_DOWN)
        self.assertEqual(p.chosen(), "b")
        p.key(quick.VK_DOWN)
        self.assertEqual(p.chosen(), "a")                           # wraps
        for ch in "br\r\x08":                                       # control characters aren't typed
            p.char(ch)
        self.assertEqual((p.query, p.chosen()), ("br", "b"))
        self.assertEqual(p.key(quick.VK_RETURN), "pick")
        p.char("z")
        self.assertIsNone(p.key(quick.VK_RETURN))                   # nothing to pick
        p.key(quick.VK_BACK)
        self.assertEqual(p.query, "br")
        self.assertEqual(p.key(quick.VK_ESCAPE), "close")
        self.assertEqual(quick.colorref("#102030"), 0x302010)

    def test_insert_types_into_the_app_but_not_a_password_box(self):
        for password, expected in ((False, [True]), (True, [False])):
            done, sent = [], []
            x = expander.Expander(lambda i, typed: "Hi {cursor}!", lambda i, ok: done.append(ok))
            x.check_password = False
            with mock.patch.object(expander.user32, "GetForegroundWindow", return_value=7), \
                 mock.patch.object(expander.user32, "MessageBeep"), \
                 mock.patch.object(expander, "_down", return_value=False), \
                 mock.patch.object(expander.time, "sleep"), \
                 mock.patch.object(expander, "classic_password_box", return_value=password), \
                 mock.patch.object(x, "_window_ok", return_value=True), \
                 mock.patch.object(expander, "send", side_effect=lambda ev, **k: sent.append(ev) or len(ev)):
                x._insert("a", 7, None)
            self.assertEqual(done, expected)
            self.assertEqual(bool(sent), not password)


class FillIns(unittest.TestCase):
    def test_names_and_values(self):
        text = "Dear {ask:Name}, {ask: Amount } for {ask:Name}."
        self.assertEqual(expander.ask_fields(text), ["Name", "Amount"])
        self.assertEqual(expander.ask_fields("{ask:} {ask:  } plain"), [])
        self.assertEqual(len(expander.ask_fields("".join(f"{{ask:f{i}}}" for i in range(14)))), 10)
        self.assertEqual(expander.plan(text, "space", "", {"Name": "{clipboard}", "Amount": "5"}),
                         ("Dear {clipboard}, 5 for {clipboard}. ", 0))          # typed as entered
        self.assertEqual(expander.plan("{ask:N}{cursor}!{clipboard}", "space", "{ask:N}", {"N": "a{cursor}"}),
                         ("a{cursor}!{ask:N}", 8))
        self.assertEqual(expander.match_case("{ask:name} paid", "/PAID"), "{ask:name} PAID")
        self.assertEqual(expander.match_case("{ask:name} paid", "/Paid"), "{ask:name} Paid")

    def test_form_keys(self):
        f = quick.Form("/x", ["A", "B"], paste=lambda: "copied\nsecond line")
        for ch in "hi\x1b":
            f.char(ch)
        self.assertIsNone(f.key(quick.VK_RETURN))                    # on to the next field
        f.char("\x16")
        f.key(quick.VK_BACK)
        self.assertEqual(f.answers(), {"A": "hi", "B": "copie"})
        f.key(quick.VK_UP)
        self.assertEqual(f.sel, 0)
        f.key(quick.VK_TAB)
        self.assertEqual(f.key(quick.VK_RETURN), "pick")
        self.assertEqual(f.key(quick.VK_ESCAPE), "close")

    def test_box_cancels_when_another_window_is_in_front(self):
        got = []
        desk = quick.Desk(lambda q: [], lambda: None, lambda *a: None)
        desk._model, desk._done, desk._hwnd, desk._target = quick.Form("/x", ["A"]), got.append, 5, 7
        with mock.patch.object(quick.u, "GetForegroundWindow", return_value=5),              mock.patch.object(quick.u, "DestroyWindow"), mock.patch.object(quick.u, "DefWindowProcW", return_value=0):
            desk._wndproc(5, 0x0113, 1, 0)
        self.assertEqual((got, desk._hwnd), ([], 5))                 # still in front: stays open
        with mock.patch.object(quick.u, "GetForegroundWindow", return_value=7),              mock.patch.object(quick.u, "DestroyWindow"):
            desk._wndproc(5, 0x0113, 1, 0)
        self.assertEqual((got, desk._hwnd), ([None], None))

    def run_worker(self, answer, *jobs):
        asked, sent, done = [], [], []
        x = expander.Expander(lambda i, typed: "Hi {ask:Name}.", lambda i, ok: done.append(ok))
        x.check_password = False

        def ask(title, names, hwnd, finish):
            asked.append((title, names, list(sent)))
            finish(answer)
            x._jobs.put(None)

        x.ask = ask
        for j in jobs:
            x._jobs.put(j)
        if answer is None:
            x._jobs.put(None)
        with mock.patch.object(expander.user32, "GetForegroundWindow", return_value=7), \
             mock.patch.object(expander.user32, "MessageBeep"), \
             mock.patch.object(expander, "_down", return_value=False), \
             mock.patch.object(expander.time, "sleep"), \
             mock.patch.object(expander, "classic_password_box", return_value=False), \
             mock.patch.object(expander, "_UIA", return_value=None), \
             mock.patch.object(x, "_window_ok", return_value=True), \
             mock.patch.object(expander, "send", side_effect=lambda ev, **k: sent.append(ev) or len(ev)):
            x._work()
            if not x._jobs.empty():                                  # the "filled" job queued before the stop marker
                x._jobs.put(None)
                x._work()
        return x, asked, sent, done

    def test_shortcut_is_erased_only_after_the_box(self):
        job = ("expand", ("/hi", "a"), "/hi", "space", 7, 0)
        x, asked, sent, done = self.run_worker({"Name": "Sam"}, job)
        self.assertEqual(asked, [("/hi", ["Name"], [])])             # nothing sent before asking
        self.assertEqual(len(sent[0]), 2 * len("/hi"))               # then the Backspaces
        self.assertEqual(len(sent[1]), 2 * len("Hi Sam. "))
        self.assertEqual(done, [True])
        self.assertEqual(x._undo, (7, "/hi", len("Hi Sam. "), 0))

    def test_cancel_leaves_the_shortcut(self):
        x, asked, sent, done = self.run_worker(None, ("expand", ("/hi", "a"), "/hi", "space", 7, 0))
        self.assertEqual((len(asked), sent, done), (1, [], []))

    def test_from_quick_search(self):
        x, asked, sent, done = self.run_worker({"Name": "Sam"}, ("insert", "a", 7))
        self.assertEqual([len(e) for e in sent], [2 * len("Hi Sam.")])       # nothing to erase
        self.assertEqual((done, x._undo), ([True], None))


class SafetyLists(unittest.TestCase):
    def test_skips(self):
        for exe in ("fenn.exe", "credentialuibroker.exe", "logonui.exe", "consent.exe"):
            self.assertIn(exe, expander.ALWAYS_SKIP)
        for exe in ("keepass.exe", "1password.exe", "bitwarden.exe"):
            self.assertIn(exe, expander.DEFAULT_EXCLUDED)

    def test_window_ok(self):
        x = expander.Expander(lambda i, typed: None, lambda i, ok: None)
        x._self_elevated = False
        x.excluded = {"code.exe"}
        with mock.patch.object(expander, "window_info", side_effect=lambda h: h):
            self.assertTrue(x._window_ok(("notepad.exe", False)))
            self.assertFalse(x._window_ok(("code.exe", False)))
            self.assertFalse(x._window_ok(("fenn.exe", False)))
            self.assertFalse(x._window_ok(("cmd.exe", True)))      # admin window: can't type into it
            self.assertFalse(x._window_ok(("cmd.exe", None)))      # unknown: assume admin
            self.assertFalse(x._window_ok((None, None)))
            x._self_elevated = True
            self.assertTrue(x._window_ok(("cmd.exe", True)))


# Dates -------------------------------------------------------------------------------------

class Dates(unittest.TestCase):
    WHEN = datetime(2026, 12, 4, 14, 5, 9)
    CFG = {"date_format": "%d/%m/%Y", "time_format": "%H:%M"}

    def test_tokens(self):
        self.assertEqual(st.fill("{date}", self.CFG, self.WHEN), "04/12/2026")
        self.assertEqual(st.fill("{time}", self.CFG, self.WHEN), "14:05")
        self.assertEqual(st.fill("{datetime}", self.CFG, self.WHEN), "04/12/2026 14:05")
        self.assertEqual(st.fill("Due {date:%Y-%m-%d}!", self.CFG, self.WHEN), "Due 2026-12-04!")
        self.assertEqual(st.fill("{other} {date", self.CFG, self.WHEN), "{other} {date")

    def test_generated_when_typed(self):
        c = Base.controller
        tmp = tempfile.mkdtemp()
        try:
            app = FakeApp(tmp)
            with mock.patch.object(fenn, "emit"):
                ctl = main.Controller(app, FakeExpander())
            sid = ctl.store.by_shortcut("/date")["id"]
            self.assertEqual(ctl.resolve(sid), datetime.now().strftime(ctl.store.settings["date_format"]))
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    def test_format_checks(self):
        self.assertEqual(st.check_format("%d.%m.%Y"), "")
        self.assertTrue(st.check_format(""))
        self.assertTrue(st.check_format("dd/mm"))
        for f in st.DATE_FORMATS + st.TIME_FORMATS:
            self.assertEqual(st.check_format(f), "", f)


# Snippet manager -----------------------------------------------------------------------------

class Manager(Base):
    def draft(self, **kw):
        d = {"shortcut": "/sig2", "name": "Sig", "text": "Line 1\nLine 2", "category": st.CUSTOM,
             "description": "", "enabled": True, "pinned": False}
        d.update(kw)
        return d

    def test_validation(self):
        s = self.store()
        self.assertEqual(s.validate(self.draft()), "")
        self.assertIn("already used", s.validate(self.draft(shortcut="/HELLO")))
        self.assertIn("spaces", s.validate(self.draft(shortcut="/a b")))
        self.assertIn("2 characters", s.validate(self.draft(shortcut="/")))
        self.assertIn("text", s.validate(self.draft(text="")))
        self.assertIn("characters", s.validate(self.draft(shortcut="/" + "x" * 40)))

    def test_create_edit_duplicate_delete(self):
        s = self.store()
        x = s.save_snippet(self.draft())
        self.assertIn("/sig2", s.table())
        s.save_snippet(dict(self.draft(), text="Changed"), x["id"])
        self.assertEqual(s.get(x["id"])["text"], "Changed")
        copy = s.duplicate(x["id"])
        self.assertEqual(copy["shortcut"], "/sig22")
        self.assertEqual(copy["text"], "Changed")
        s.delete(x["id"])
        self.assertIsNone(s.get(x["id"]))
        self.assertNotIn("/sig2", s.table())

    def test_enable_disable_and_pin(self):
        s = self.store()
        hi = s.by_shortcut("/hi")
        s.set_flag(hi["id"], "enabled", False)
        self.assertNotIn("/hi", s.table())
        s.set_flag(hi["id"], "pinned", True)
        self.assertEqual(s.search()[0]["id"], hi["id"])

    def test_search(self):
        s = self.store()
        self.assertEqual([x["shortcut"] for x in s.search("console")], ["/console"])
        self.assertEqual([x["shortcut"] for x in s.search("PAYMENT")], ["/payment"])
        self.assertEqual([x["shortcut"] for x in s.search("\u20b9")], ["/rupee"])
        self.assertEqual({x["category"] for x in s.search("", st.SPECIAL)}, {st.SPECIAL})

    def test_restore_and_reset(self):
        s = self.store()
        s.save_snippet({"shortcut": "/email", "text": "me@example.org"}, s.by_shortcut("/email")["id"])
        s.delete(s.by_shortcut("/brb")["id"])
        s.save_snippet(dict(self.draft(), shortcut="/hi", text="Yo"), s.by_shortcut("/hi")["id"])
        self.assertEqual(len(s.missing_builtins()), 1)
        self.assertEqual(s.restore_builtins(), 1)
        self.assertEqual(s.by_shortcut("/hi")["text"], "Yo")            # restore doesn't undo edits
        s.restore_builtins(reset=True)
        self.assertEqual(s.by_shortcut("/hi")["text"], "Hi there!")
        self.assertEqual(s.by_shortcut("/email")["text"], "me@example.org")   # your details are kept

    def test_restore_when_shortcut_taken(self):
        s = self.store()
        s.delete(s.by_shortcut("/np")["id"])
        s.save_snippet(self.draft(shortcut="/np", text="mine"))
        s.restore_builtins()
        self.assertEqual(s.by_shortcut("/np")["text"], "mine")
        self.assertEqual(s.by_shortcut("/np2")["text"], "No problem!")

    def test_categories(self):
        s = self.store()
        c, err = s.add_category("Support")
        self.assertEqual(err, "")
        self.assertTrue(s.add_category("support")[1])
        self.assertEqual(s.rename_category(c["id"], "Support replies"), "")
        self.assertTrue(s.rename_category(c["id"], "Developer"))
        x = s.save_snippet(self.draft(category=c["id"]))
        c["enabled"] = False
        self.assertNotIn("/sig2", s.table())
        self.assertEqual(s.delete_category(c["id"]), 1)
        self.assertEqual(s.get(x["id"])["category"], st.CUSTOM)
        self.assertEqual(s.delete_category(st.CUSTOM), 0)
        self.assertIsNotNone(s.category(st.CUSTOM))
        self.assertEqual(s.move_all(st.SPECIAL, st.DEVELOPER), 9)

    def test_usage_never_stores_text(self):
        s = self.store()
        hi = s.by_shortcut("/hi")["id"]
        s.record(hi)
        s.record(hi)
        s.flush()
        self.assertEqual(s.usage["counts"][hi], 2)
        self.assertEqual(s.usage["recent"], [hi])
        raw = open(os.path.join(self.dir, "usage.json"), encoding="utf-8").read()
        self.assertNotIn("Hi there", raw)
        s.clear_usage()
        self.assertEqual(s.usage["total"], 0)


# Import / export --------------------------------------------------------------------------------

class ImportExport(Base):
    def test_round_trip(self):
        s = self.store()
        data = s.export_data()
        self.assertEqual(len(data["snippets"]), len(s.snippets))
        self.assertEqual(data["app"], "fenn-text-expander")
        other = st.Store(lambda n, d=None: None, lambda n, v: None)
        for x in list(other.snippets):
            other.delete(x["id"])
        plan = other.parse_import(json.loads(json.dumps(data)))
        filled = len(s.snippets) - 4                 # /email /phone /address /sign are empty: nothing to import
        self.assertEqual((len(plan["new"]), plan["invalid"]), (filled, 4))
        self.assertEqual(other.apply_import(plan), (filled, 0, 0))
        self.assertEqual(other.by_shortcut("/rupee")["text"], "\u20b9")

    def test_selected_categories(self):
        s = self.store()
        data = s.export_data({st.SPECIAL})
        self.assertEqual(len(data["snippets"]), 9)
        self.assertEqual([c["name"] for c in data["categories"]], ["Special Characters"])

    def test_conflicts(self):
        s = self.store()
        raw = {"snippets": [{"shortcut": "/hi", "text": "Howdy", "category": "Imported"},
                            {"shortcut": "/new1", "text": "N"}, {"shortcut": "/x"}, {"shortcut": "/new1", "text": "dup"}, 7]}
        plan = s.parse_import(raw)
        self.assertEqual((len(plan["new"]), len(plan["conflicts"]), plan["invalid"]), (1, 1, 3))
        self.assertIn("Imported", plan["new_categories"])
        self.assertEqual(s.by_shortcut("/hi")["text"], "Hi there!")          # preview changes nothing
        self.assertEqual(s.apply_import(plan, "skip"), (1, 0, 1))
        self.assertEqual(s.by_shortcut("/hi")["text"], "Hi there!")

    def test_replace_and_rename(self):
        s = self.store()
        plan = s.parse_import([{"shortcut": "/hi", "text": "Howdy"}])
        self.assertEqual(s.apply_import(plan, "rename"), (1, 0, 0))
        self.assertEqual(s.by_shortcut("/hi2")["text"], "Howdy")
        self.assertEqual(s.by_shortcut("/hi")["text"], "Hi there!")
        plan = s.parse_import([{"shortcut": "/hi", "text": "Howdy"}])
        self.assertEqual(s.apply_import(plan, "replace"), (0, 1, 0))
        self.assertEqual(s.by_shortcut("/hi")["text"], "Howdy")

    def test_simple_map(self):
        s = self.store()
        plan = s.parse_import({"/ty": "Thank you", "/yw": "You're welcome"})
        self.assertEqual(len(plan["new"]), 2)

    def test_rejects_other_json(self):
        s = self.store()
        for bad in ({"a": 1}, 5, "text", None):
            with self.assertRaises(ValueError):
                s.parse_import(bad)


# Screens and events ------------------------------------------------------------------------------

class Screens(Base):
    def all_views(self, c):
        out = {}
        for name in ("home", "categories", "settings", "export", "import"):
            c.go(name)
            out[name] = c
            yield name, getattr(views, {"import": "import_page"}.get(name, name))(c)
        c.open_editor(c.store.by_shortcut("/sign"))
        yield "edit-personal", views.editor(c)
        c.open_editor()
        c.tried_save = True
        yield "edit-new-invalid", views.editor(c)

    def test_every_screen_follows_the_rules(self):
        c = self.controller()
        for name, view in self.all_views(c):
            with self.subTest(name):
                walk(view)
                json.dumps(view)

    def test_confirm_states_render(self):
        c = self.controller()
        hi = c.store.by_shortcut("/hi")["id"]
        self.assertNotIn(f"del:{hi}", ids(views.home(c)))           # deleting happens in the editor
        c.open_editor(c.store.get(hi))
        c.confirm = f"del:{hi}"
        self.assertIn(f"delyes:{hi}", ids(views.editor(c)))
        self.assertNotIn(f"del:{hi}", ids(views.editor(c)))          # one Delete button at a time
        c.go("settings")
        c.confirm = "reset"
        self.assertIn("resetyes", ids(views.settings(c)))
        c.confirm = "clear"
        self.assertIn("clearyes", ids(views.settings(c)))
        c.go("categories")
        c.confirm = f"cdel:{st.DEVELOPER}"
        self.assertIn(f"cdelyes:{st.DEVELOPER}", ids(views.categories(c)))

    def test_tile_sizes(self):
        c = self.controller()
        for w, h in ((300, 104), (130, 104), (104, 60), (None, None)):
            self.app.tile_width, self.app.tile_height = w, h
            walk(views.tile(c))
        c.store.record(c.store.by_shortcut("/hi")["id"])
        self.app.tile_width = 300
        self.assertIn("/hi", json.dumps(views.tile(c)))

    def test_error_shown(self):
        c = self.controller()
        c.expander.error = "Windows refused the keyboard hook (error 5)."
        self.assertIn("refused", json.dumps(views.home(c)))

    def test_actions(self):
        self.assertEqual([a["id"] for a in views.PAGE_ACTIONS], ["go:settings", "go:categories", "go:home"])


class Events(Base):
    def test_hotkey_switches(self):
        c = self.controller()
        c.desk = mock.Mock()
        c.desk.set_keys.return_value = []
        c.apply()
        c.desk.set_keys.assert_called_with(["search", "pause"])
        c.on_event({"id": "hotkey:pause", "kind": "change", "value": False})
        c.desk.set_keys.assert_called_with(["search"])
        c.on_event({"id": "hotkey:nope", "kind": "change", "value": False})
        self.assertNotIn("hotkey_nope", c.store.settings)
        c.store.flush()
        self.assertFalse(main.Controller(self.app, FakeExpander()).store.settings["hotkey_pause"])

    def test_pause_hotkey_and_quick_search_results(self):
        c = self.controller()
        c.app.page_open = False
        with mock.patch.object(c, "_send") as sent:
            c.on_pause()
            self.assertFalse(c.expander.running)
            self.assertIn("pause-circle", str(sent.call_args_list))
            c.on_pause()
            self.assertTrue(c.expander.running)
            c.on_pause()
            c.on_event({"id": "enabled", "kind": "change", "value": True})      # the switch, not the hotkey
        self.assertTrue(c.expander.running)
        badges = [a.args[1]["badge"] for a in sent.call_args_list if a.args[0] == "badge"]
        self.assertIsNone(badges[-1])
        brb = c.store.by_shortcut("/brb")["id"]
        c.store.record(brb)
        found = c.find("")
        self.assertEqual(found[0][0], brb)                          # recent first
        self.assertEqual(len(found), len({x[0] for x in found}))
        self.assertNotIn("/email", [x[1] for x in found])           # not filled in, so not typable
        self.assertEqual(c.find("brb")[0][2], "Be right back.")

    def test_capitals_only_when_typed_differently_from_saved(self):
        c = self.controller()
        s = c.store.by_shortcut("/hi")
        self.assertEqual(c.resolve(s["id"], "/HI"), "HI THERE!")
        self.assertEqual(c.resolve(s["id"], "/hi"), "Hi there!")
        self.assertEqual(c.resolve(s["id"]), "Hi there!")
        s["shortcut"] = "/HI"                                               # saved with capitals
        self.assertEqual(c.resolve(s["id"], "/HI"), "Hi there!")           # typed as saved: unchanged

    def test_cursor_button_adds_one_marker(self):
        c = self.controller()
        c.draft = {"lines": ["Dear"]}
        c.ev_tok("cursor", "click", None)
        c.ev_tok("cursor", "click", None)
        self.assertEqual(c.draft["lines"], ["Dear {cursor}"])

    def test_global_toggle_starts_and_stops_the_hook(self):
        c = self.controller()
        self.assertTrue(c.expander.running)
        self.ev(c, "enabled", "change", False)
        self.assertFalse(c.expander.running)
        self.assertFalse(self.store().settings["enabled"])
        self.ev(c, "enabled", "change", True)
        self.assertTrue(c.expander.running)

    def test_start_off_setting(self):
        c = self.controller()
        self.ev(c, "go", value=None)
        c.on_event({"id": "start_on", "kind": "change", "value": False})
        c2 = main.Controller(self.app, FakeExpander())
        self.assertFalse(c2.store.settings["enabled"])

    def test_create_snippet_through_the_editor(self):
        c = self.controller()
        self.ev(c, "new")
        self.assertEqual(c.view, "edit")
        self.ev(c, "f:shortcut", "change", "/addr2")
        self.ev(c, "f:name", "change", "Office")
        self.ev(c, "ln:0", "change", "12 Example Street")
        self.ev(c, "ln:0", "submit", "12 Example Street")
        self.ev(c, "ln:1", "change", "Springfield")
        self.ev(c, "tok:date")
        self.ev(c, "dcat", "change", {"index": 1, "label": "Business"})
        self.ev(c, "save")
        self.assertEqual(c.view, "home")
        x = c.store.by_shortcut("/addr2")
        self.assertEqual(x["text"], "12 Example Street\nSpringfield {date}")
        self.assertEqual(x["category"], st.BUSINESS)
        self.assertIn("/addr2", c.expander.config[0])            # the hook knows it straight away
        self.assertIn("/addr2", json.dumps(self.store().snippets))   # and it's saved

    def test_duplicate_shortcut_blocked(self):
        c = self.controller()
        self.ev(c, "new")
        self.ev(c, "f:shortcut", "change", "/hello")
        self.ev(c, "ln:0", "change", "x")
        self.ev(c, "save")
        self.assertEqual(c.view, "edit")
        self.assertIn("already used", json.dumps(self.page()))

    def test_personal_snippet_fill_in(self):
        c = self.controller()
        sid = c.store.by_shortcut("/email")["id"]
        self.assertNotIn("/email", c.expander.config[0])
        self.ev(c, f"edit:{sid}")
        self.ev(c, "ln:0", "change", "me@example.org")
        self.ev(c, "save")
        self.assertIn("/email", c.expander.config[0])

    def test_delete_needs_confirmation(self):
        c = self.controller()
        sid = c.store.by_shortcut("/brb")["id"]
        self.ev(c, f"del:{sid}")
        self.assertIsNotNone(c.store.get(sid))
        self.ev(c, "delno")
        self.assertIsNotNone(c.store.get(sid))
        self.ev(c, f"del:{sid}")
        self.ev(c, f"delyes:{sid}")
        self.assertIsNone(c.store.get(sid))

    def test_row_toggle_and_pin(self):
        c = self.controller()
        sid = c.store.by_shortcut("/omw")["id"]
        self.ev(c, f"on:{sid}", "change", False)
        self.assertNotIn("/omw", c.expander.config[0])
        self.ev(c, f"pin:{sid}")
        self.assertTrue(c.store.get(sid)["pinned"])

    def test_search_and_categories(self):
        c = self.controller()
        self.ev(c, "q", "change", "git")
        self.assertIn("/gitpull", json.dumps(self.page()))
        self.assertNotIn("/hello", json.dumps(self.page()))
        self.ev(c, "q", "change", "")
        labels, keys = views.category_tabs(c)
        self.ev(c, "cat", "change", {"index": keys.index(st.SPECIAL), "label": "Special"})
        page = json.dumps(self.page())
        self.assertIn("/rupee", page)
        self.assertNotIn("/hello", page)

    def test_triggers(self):
        c = self.controller()
        self.ev(c, "trig:tab", "change", True)
        self.assertEqual(c.expander.config[1], ["space", "tab"])
        self.ev(c, "trig:space", "change", False)
        self.ev(c, "trig:tab", "change", False)
        self.assertEqual(c.store.settings["triggers"], ["tab"])     # at least one stays
        self.assertTrue(c.notice_bad)

    def test_formats(self):
        c = self.controller()
        self.ev(c, "df", "change", {"index": 2})
        self.assertEqual(c.store.settings["date_format"], "%Y-%m-%d")
        self.ev(c, "tfc", "change", "%H.%M")
        self.ev(c, "tfset")
        self.assertEqual(c.store.settings["time_format"], "%H.%M")
        self.ev(c, "dfc", "change", "nonsense")
        self.ev(c, "dfset")
        self.assertEqual(c.store.settings["date_format"], "%Y-%m-%d")

    def test_excluded_apps(self):
        c = self.controller()
        self.ev(c, "exin", "change", r'"C:\Program Files\App\Code.exe"')
        self.ev(c, "exadd")
        self.assertIn("code.exe", c.expander.config[2])
        self.ev(c, "exdel:0")
        self.assertNotIn("code.exe", c.store.settings["excluded"])
        self.assertIn("keepass.exe", c.expander.config[2])

    def test_categories_page(self):
        c = self.controller()
        self.ev(c, "go:categories")
        self.ev(c, "cnew", "change", "Support")
        self.ev(c, "cadd")
        cid = c.store.categories[-1]["id"]
        self.ev(c, f"cname:{cid}", "change", "Support replies")
        self.ev(c, f"cren:{cid}")
        self.assertEqual(c.store.category(cid)["name"], "Support replies")
        self.ev(c, f"cen:{st.DEVELOPER}", "change", False)
        self.assertNotIn("/console", c.expander.config[0])
        self.ev(c, f"cdel:{cid}")
        self.ev(c, f"cdelyes:{cid}")
        self.assertIsNone(c.store.category(cid))

    def test_expanded_message_counts(self):
        c = self.controller()
        sid = c.store.by_shortcut("/hi")["id"]
        c.on_expanded({"type": "expanded", "id": sid, "ok": True})
        c.on_expanded({"type": "expanded", "id": sid, "ok": False})
        self.assertEqual(c.store.usage["counts"][sid], 1)

    def test_export_and_import_flow(self):
        c = self.controller()
        with mock.patch.object(main, "export_dir", return_value=os.path.join(self.dir, "exports")):
            self.ev(c, "go:export")
            self.ev(c, f"xsel:{st.DEVELOPER}", "change", True)
            self.ev(c, "xsel")
            path = c.last_export
            self.assertTrue(os.path.exists(path))
            self.ev(c, "xopen")
            self.assertEqual(self.app.opened, [os.path.dirname(path)])
            data = json.load(open(path, encoding="utf-8"))
            self.assertEqual(len(data["snippets"]), 8)
            data["snippets"][0]["text"] = "console.info()"
            data["snippets"].append({"shortcut": "/fresh", "text": "new one", "category": "Developer"})
            json.dump(data, open(path, "w", encoding="utf-8"))
            self.ev(c, "go:import")
            self.assertEqual(c.latest_export[0], path)
            self.ev(c, "ilatest")
            self.assertEqual((len(c.plan["new"]), len(c.plan["conflicts"])), (1, 8))
            self.assertEqual(c.store.by_shortcut("/console")["text"], "console.log()")
            self.ev(c, "imode", "change", {"index": 1})
            self.assertIn("replace 8", json.dumps(self.page()))
            self.ev(c, "igo")
            self.assertEqual(c.store.by_shortcut("/console")["text"], "console.info()")
            self.assertEqual(c.store.by_shortcut("/fresh")["text"], "new one")

    def test_import_errors(self):
        c = self.controller()
        self.ev(c, "go:import")
        self.ev(c, "ipath", "change", os.path.join(self.dir, "missing.json"))
        self.ev(c, "ipreview")
        self.assertTrue(c.notice_bad)
        bad = os.path.join(self.dir, "bad.json")
        open(bad, "w").write("{oops")
        self.ev(c, "ipath", "submit", f'"{bad}"')
        self.assertIn("valid JSON", c.notice)
        self.assertIsNone(c.plan)

    def test_typing_in_inputs_is_quiet(self):
        c = self.controller()
        self.ev(c, "new")
        n = len(self.sent)
        self.ev(c, "ln:0", "change", "abc")
        self.ev(c, "f:name", "change", "N")
        self.assertEqual(len(self.sent), n)                        # no redraw per keystroke

    def test_unknown_event_ignored(self):
        c = self.controller()
        self.ev(c, "nonsense:1")
        self.ev(c, "edit:missing")
        self.ev(c, "ln:99", "change", "x")


# Performance ------------------------------------------------------------------------------------

class Performance(Base):
    N = 5000

    def big_store(self):
        s = self.store()
        for i in range(self.N):
            s.snippets.append({"id": f"u:{i}", "name": f"Snippet {i}", "shortcut": f"/s{i}",
                               "text": f"Text number {i} " * 3, "category": st.CUSTOM, "description": "",
                               "enabled": True, "pinned": i % 500 == 0, "builtin": False, "personal": False})
        return s

    def test_thousands_of_snippets(self):
        s = self.big_store()
        t = time.perf_counter()
        table = s.table()
        t_table = time.perf_counter() - t
        self.assertEqual(len(table), self.N + len(st.DEFAULT_SNIPPETS) - 4)
        t = time.perf_counter()
        found = s.search("number 4999")
        t_search = time.perf_counter() - t
        self.assertEqual(found[0]["shortcut"], "/s4999")
        m = expander.Matcher()
        m.load(table)
        keys = "hello there /s4321 " * 50
        t = time.perf_counter()
        hits = 0
        for ch in keys:                          # the hook matches only when a trigger key arrives
            if ch == " ":
                hits += m.match() is not None
                m.reset(boundary=True)
            else:
                m.feed(ch)
        per_key = (time.perf_counter() - t) / len(keys)
        self.assertEqual(hits, 50)
        c = main.Controller(self.app, FakeExpander())
        c.store = s
        t = time.perf_counter()
        view = views.home(c)
        t_view = time.perf_counter() - t
        print(f"\n  {self.N} snippets: table {t_table * 1000:.1f} ms, search {t_search * 1000:.1f} ms, "
              f"matcher {per_key * 1e6:.1f} \u00b5s/key, home page {t_view * 1000:.1f} ms, "
              f"page JSON {len(json.dumps(view)) // 1024} KB")
        self.assertLess(per_key, 0.0002)          # far below the hook's time limit
        self.assertLess(t_table, 0.2)
        self.assertLess(t_search, 0.2)
        self.assertLess(t_view, 0.2)
        self.assertLess(len(json.dumps(view)), 200_000)   # paginated, not 5000 rows

    def test_store_load_and_save_time(self):
        s = self.big_store()
        s.touch("snippets")
        t = time.perf_counter()
        s.flush()
        st.Store(self.app.load, self.app.save)
        self.assertLess(time.perf_counter() - t, 1.0)


if __name__ == "__main__":
    unittest.main()
