# Changelog

## 1.4.2 (2026-12-14)

- Ported Text Expander to a native Windows x64 Rust executable. Existing settings, snippets, and categories carry over.
- Fixed Backspace undo and sped up long expansions in compatible Windows edit controls.
- Redesigned the 2×1 and 2×2 notch tiles and fixed clipping when Fenn reports fractional slot dimensions.

## 1.4.1 (2026-12-11)

- **Fixed:** on some PCs the fill-in box closed the moment it opened, so `{ask:Name}` snippets never asked anything.
  The box now takes focus back if Windows moves it away in the first moments; after that it still closes when
  you switch to another window.

## 1.4.0 (2026-12-09)

- **Fill-in fields:** `{ask:Name}` in a snippet opens a small box and types what you enter. New **Fill-in** button
  in the editor.
- The search and fill-in boxes close as soon as another window comes to the front.

## 1.3.0 (2026-12-08)

- **Quick search:** Ctrl+Alt+Shift+F opens a search box over the app you're in. Pick a snippet and it is typed there.
- **Pause hotkey:** Ctrl+Alt+Shift+P turns expansion off and on.
- Each hotkey has its own on/off switch in Settings.
- **Clipboard:** `{clipboard}` in a snippet types whatever you copied last.
- **Date math:** `{date+7}` is a week from today, `{date-1}` yesterday, `{date+2w}` two weeks ahead.
- New banner and screenshots.

## 1.2.0 (released as part of 1.3.0)

- **Cleaner list:** each snippet is two lines (what you type, what you get), so more fit on screen.
- Delete moved into the editor, away from the everyday buttons. Confirmations highlight the safe choice.
- The four counters at the top are gone; the status card says how many shortcuts are ready.
- **Fixed:** the editor named Space even when you expand with Tab or Enter, and said a deleted custom snippet
  could be restored.

## 1.1.0 (2026-12-05)

- **Cursor position:** put `{cursor}` in a snippet (the new **Cursor** button in the editor) and the cursor lands
  there after the text is typed, e.g. `Dear {cursor},` and a sign-off below it.
- **Backspace to undo:** press Backspace straight after an expansion and the text turns back into the shortcut you
  typed.
- **Match capitals:** `/Thanks` types the text with a capital first letter, `/THANKS` types it all in capitals.
- **Fixed:** after typing a word and Space, then Backspace, a shortcut typed next no longer expands inside the word.

## 1.0.0 (2026-12-04)

First release.

- Text expansion in any Windows app: type a shortcut, then Space (Tab and Enter can be turned on).
- 37 built-in snippets in four categories: everyday replies, business, developer and special characters.
  /email, /phone, /address and /sign start empty and expand once you fill them in.
- /date, /time and /datetime, plus {date}, {time}, {datetime} and {date:%Y} inside any snippet, filled in when you type them.
- Snippet manager: search, category tabs, pinned and recent, add, edit (multi-line), duplicate, delete, turn on or off, usage counts.
- Categories: create, rename, delete, turn a whole category on or off.
- Import and export as JSON, with a preview and a choice for shortcuts you already have (skip, replace or keep both).
- Skips password fields, Windows sign-in and permission prompts, admin windows, Fenn itself, common password managers
  and any programs you list.
