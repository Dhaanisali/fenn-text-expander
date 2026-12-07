# Changelog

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
