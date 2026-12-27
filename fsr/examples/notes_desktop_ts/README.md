# notes_desktop_ts

A notes reader that runs in a desktop window. The loader reads the notes under `app/notes/` from disk with `file`. In the window, one button opens the system's file dialog, another opens a link in the system's browser and a third hands the open note to the system's share sheet, all through `@snapfire/fsr/desktop`.

| It shows | Where |
| --- | --- |
| A loader listing and reading files | `file.list` and `file.read` in `routes/page.loader.ts` |
| The directories a host may read | `[files] roots` in `config/fsr.common.toml` |
| A path outside those directories refused, with the reason on the page | `/?path=/etc/hosts` |
| The system's open dialog | `openFile` in `src/picker.tsx` |
| A link handed to the system's browser | `openExternal` in `src/picker.tsx` |
| The open note handed to the system's share sheet | `share` in `src/picker.tsx`, with the path `file.realPath` answers in the loader |
| The window's name and menu | `[desktop] name` in `config/fsr.common.toml` |
| A file opened from Finder shown as the note | `onOpenFiles` in `src/picker.tsx` |
| The app `fsr package` writes | `[desktop] identifier` and `[[desktop.documents]]` in `config/fsr.common.toml` |

## Run it

An `fsr` built with the `desktop` feature opens the window:

```sh
cargo install snapfire_fsr_cli --features desktop
fsr dev app --desktop
```

For the production build:

```sh
fsr build app
fsr serve app --desktop
```

Without `--desktop` the same page serves at `http://127.0.0.1:32240`. The notes still read and each button says it runs only in an `fsr --desktop` window.

## Opening a note

`openFile` answers the paths the user chose. It answers `null` when the dialog is cancelled. The page navigates to `/?path=<path>` and the loader reads it:

```ts
const paths = await openFile({ filters: [{ name: "Notes", extensions: ["md", "txt"] }] });
if (paths) navigate(`/?path=${encodeURIComponent(paths[0])}`);
```

The dialog can pick any file and the note opens wherever it is: the window grants the host's `file` each path a dialog answers or the system opens the app with. A path typed into the address by hand, outside `[files] roots`, still shows the refusal the loader caught.

## Sharing a note

`share` takes absolute paths, so the loader answers the open note's with `file.realPath` and the page hands it to the button:

```ts
const chosen = await share([note]);
```

The sheet opens at the button, with AirDrop, Messages and Mail on macOS. `share` answers `false` when the sheet is closed with nothing chosen.

## Packaging it

`fsr package` writes `dist/macos/Notes.app`, signed ad hoc, with `fsr-desktop` as its binary:

```sh
fsr package app
open dist/macos/Notes.app
open -a "$PWD/dist/macos/Notes.app" app/notes/welcome.md
```

The second `open` hands the file to the running app. The page shows it through `onOpenFiles`. Markdown and text files offer Notes under Open With.

The app's tree carries what `fsr bundle` carries. `app/notes/` is not part of it. In the packaged app the note list fails to read, so the page answers with an error until the notes are placed in `Notes.app/Contents/Resources/fsr/app/notes`.
