<p align="center">
  <img src="docs/banner.png" alt="Text Expander for Fenn: Type less. Say it all. Screens for the snippet list, quick search, the editor, the fill-in box and settings.">
</p>

<p align="center">
  <a href="https://fenn.click/plugins/text-expander"><b>Install in Fenn</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Dhaanisali/fenn-text-expander/releases/latest">Download</a>
  &nbsp;·&nbsp;
  <a href="GUIDE.md">Picture guide</a>
  &nbsp;·&nbsp;
  <a href="CHANGELOG.md">What's new</a>
</p>

## Why you'll like it

- **Type less.** `/thanks`, press **Space**, and the full text appears in any app.
- **Make it yours.** Your own multi-line snippets and categories, on top of 37 built-in ones.
- **Quick search.** Forgot the code? **Ctrl+Alt+Shift+F**, find it, press Enter.
- **Fill-in fields.** `Dear {ask:Name},` asks for the name as you expand.
- **Smart snippets.** Your clipboard, a cursor position, today's date or next week's.
- **Smart typing.** Matching capitals, Backspace to undo, and **Ctrl+Alt+Shift+P** to pause.
- **Safe.** Skips password fields and password managers. Nothing you type is logged or sent.
- **Native Windows x64 build.** Runs without a separate language runtime.

## A quick look

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/page-everyday.png" alt="Snippet list on the Everyday tab, with expansion turned on"></td>
    <td width="50%"><img src="docs/screenshots/search-box.png" alt="Quick search box listing snippets, with keys to choose, type and close"></td>
  </tr>
  <tr>
    <td align="center">Your snippets</td>
    <td align="center">Quick search</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/page-editor.png" alt="New snippet editor using fill-in, clipboard and date math tokens"></td>
    <td width="50%"><img src="docs/screenshots/page-categories.png" alt="Categories screen with a switch for each group"></td>
  </tr>
  <tr>
    <td align="center">Make your own</td>
    <td align="center">Categories</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/page-settings.png" alt="Settings with hotkey switches, excluded apps, import and export"></td>
    <td width="50%"><img src="docs/screenshots/fill-in.png" alt="Fill-in box asking for a name, an amount and a due date"></td>
  </tr>
  <tr>
    <td align="center">Settings</td>
    <td align="center">Fill-in fields</td>
  </tr>
</table>

## Install

**From the marketplace:** open [Text Expander on fenn.click](https://fenn.click/plugins/text-expander), press
**Install in Fenn**, then **Install** in Fenn. Open the notch and click the **Text Expander** tile.

**By hand:**

1. Download the ZIP from the [latest release](https://github.com/Dhaanisali/fenn-text-expander/releases/latest).
2. Extract it and copy the `text-expander` folder into `%APPDATA%\Fenn\plugins\`.
3. Fenn loads it within a few seconds. Open the notch and click the **Text Expander** tile.

To update the Rust build by hand, close Fenn, replace the executable and manifest, then reopen Fenn. Your snippets are kept.

## Privacy

- Keys are checked on your PC as you type. Only the last few characters (as many as your longest shortcut) are held in
  memory, and they are forgotten when you switch windows, click, use arrow keys or press a shortcut such as Ctrl+C.
  Nothing you type is logged, saved or sent anywhere.
- The keyboard listener runs only while expansion is on. Turning it off removes it. The two hotkeys are registered
  with Windows and don't need it.
- **It never expands in:**
  - password fields (checked with Windows UI Automation, plus classic password boxes);
  - the Windows sign-in, lock and permission (UAC) screens;
  - Fenn itself;
  - KeePass, KeePassXC, 1Password, Bitwarden, LastPass, Dashlane, Enpass and Proton Pass;
  - any program you add.
- **Admin windows are skipped,** because Windows doesn't let a normal program type into them. The plugin skips them
  rather than half-expanding.
- **Usage history** keeps only how many times each snippet was used and which ones were used last, never the text
  around it.
- `{clipboard}` reads your clipboard only while typing a snippet that contains it, and keeps no copy.
- What you enter in a fill-in box is typed once and not saved.
- No network code, no AI, no external services.

<details>
<summary><b>More details</b>: shortcuts, settings, import and export, tests, size and speed</summary>

### How to use

Type a shortcut at the start of a word and press **Space**. The shortcut is erased, the text is typed in, and the space
follows. Shortcuts aren't case-sensitive, and they never fire in the middle of a word (`x/hi` stays as it is).

- **Capitals:** `/Hi` types the text with a capital first letter, `/HI` types it all in capitals.
- **Undo:** press **Backspace** straight after an expansion and you get the shortcut back (`/hi`), so you can keep
  typing it as plain text.

| Category | Shortcuts |
|---|---|
| Everyday | `/hello` `/hi` `/thanks` `/welcome` `/sorry` `/brb` `/omw` `/np` `/date` `/time` `/datetime` |
| Business | `/email` `/phone` `/address` `/sign` `/regards` `/followup` `/invoice` `/payment` `/meeting` |
| Developer | `/console` `/arrow` `/fn` `/todo` `/fixme` `/gitstatus` `/gitpull` `/npmdev` |
| Special characters | `/copy` © `/reg` ® `/tm` ™ `/check` ✓ `/cross` ✕ `/arrowright` → `/degree` ° `/rupee` ₹ `/bullet` • |

`/email`, `/phone`, `/address` and `/sign` start empty, because the plugin won't invent your details. Click the pencil
next to one and fill it in, and from then on it expands.

### Hotkeys

- **Ctrl+Alt+Shift+F, quick search:** a small box opens over your app. Type to search, choose with Up and Down, press Enter
  or click, and the snippet is typed where you were. Esc closes it.
- **Ctrl+Alt+Shift+P, pause or resume:** turns expansion off and on. A pause mark shows on the notch while it's off.

Each hotkey has its own switch in Settings, in case another app needs the same keys.

### Your own snippets

Click **New** and enter:

- a shortcut (2–32 characters, no spaces);
- a name;
- the text, line by line (press Enter in a line to add the next one);
- a category, an optional description, and whether it is on or pinned.

The **Date**, **Time** and **Both** buttons insert `{date}`, `{time}` and `{datetime}`. These are filled in at the
moment you type the shortcut. For a one-off format, use `{date:%d.%m.%Y}`. To count from today, use `{date+7}`,
`{date-1}` or `{date+2w}`.

The **Clipboard** button inserts `{clipboard}`, which types whatever you copied last. The clipboard is read only at
that moment, and only for a snippet that has it.

The **Fill-in** button inserts `{ask:Name}`. Change `Name` to whatever you want to be asked, such as `{ask:Amount}`.
When you use the snippet, a small box asks for each one: **Enter** moves down and types the text after the last, **Esc**
or clicking elsewhere cancels and leaves your shortcut as it was. The same name used twice is asked once. Ctrl+V pastes
into a field. Up to 10 fields per snippet.

The **Cursor** button inserts `{cursor}`: after the text is typed, the cursor goes back to that spot, so you can fill
in a name or an amount. The preview shows it as `|`. With a cursor, the trigger Space isn't added at the end.

The list has search, category tabs, **Pinned** and **Recent**. Each snippet has a pin, an on/off switch and edit.
Duplicate and Delete are in the editor. Two snippets can't share a shortcut.

### Settings

The gear icon opens the settings:

- **Turning it on or off:** text expansion itself, and whether it turns on when Fenn starts.
- **Trigger keys:** Space, Tab and Enter. Tab and Enter expand without being sent, so Enter won't post a chat message
  by accident.
- **Formats:** date and time, from presets or your own (`%d %b %Y`, `%H:%M`, ...).
- **Never expand in:** add program names such as `code.exe`.
- **Snippets:** import, export, restore deleted built-ins, and reset built-ins (your filled-in details are kept).
- **Usage:** clear the usage history.

The folder icon opens **Categories**. There you can rename a category, turn all its snippets on or off at once, delete
it (its snippets move to *My Custom Snippets*) or add a new one.

### Import and export

**Export** saves a JSON file in `Documents\Fenn Text Expander\`, with all categories or only the ones you pick.

**Import** takes the path of a JSON file, or offers your latest export. It shows a preview first: new snippets, the
shortcuts you already have (yours next to the file's) and anything unreadable. For shortcuts you already have, pick
one of these:

- **Skip** keeps yours.
- **Replace** uses the file's.
- **Keep both** imports the file's as `/hi2`, and so on.

Nothing changes until you click Import. Besides its own exports, it reads a plain list of snippets or a simple
`{"/ty": "Thank you"}` map.

### Measurements from the previous Python version

Package size and file count are for 1.4.0.

| | |
|---|---|
| Package | about 150 KB (11 files) |
| Data | about 11 KB for the 37 built-ins |
| Memory, whole plugin process | about 20 MB working set, 13 MB private, with expansion on or off |
| CPU while idle | 0 s over 30 s (off); 0.016 s over 20 s (on) |
| Work per key press | about 11 µs, including the Windows calls |
| With 5,000 snippets | 1–2 ms to rebuild the shortcut table or search, 0.3 µs per key to match, 3–5 ms to draw the list (paginated, 40 at a time) |

### Known limits

- Fenn's text inputs are single-line, so the editor edits a snippet one line at a time.
- Apps running as administrator don't get expansions (see above).
- The two hotkeys can be switched off but not changed to other keys.
- Fill-in fields take one line each. Clicking away from the box cancels it, so copy what you need first.
- When expansion uses keystrokes, new lines are typed as Shift+Enter. A few apps handle this shortcut differently.

### Tests

Build the native executable from a Windows Rust toolchain with `cargo build --locked --release`.
Run the Rust tests with `cargo test --locked`. To include the Python view comparison, set
`FENN_TEST_PYTHON` to Fenn's bundled `python.exe` and run `cargo test --locked -- --include-ignored`.

The Python baseline tests can still be run with Fenn's bundled runtime.

```powershell
& "$env:LOCALAPPDATA\Fenn\runtimes\python\python.exe" -m unittest discover -s tests -v
```

There are 87 tests. They never install a hook or type anything. They cover:

- the shortcut matching and the keystrokes it would send;
- the built-ins, the store, categories and dates;
- import and export;
- every screen against Fenn's layout rules, and the event handling;
- performance with 5,000 snippets.

</details>

## Credits

Made by Dhaanis Ali. Built for [Fenn](https://fenn.click) by Gegucha.

## Licence

MIT (see [LICENSE](LICENSE)). `fenn.py` is Fenn's own helper and is not covered by it (see [NOTICE.md](NOTICE.md)).
