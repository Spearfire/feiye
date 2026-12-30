# Architecture

```
apps/desktop      Tauri 2 shell + React/shadcn UI      (the only place that knows about windows and webviews)
apps/devserver    Same commands over localhost HTTP    (development and UI tests)
apps/setup        Small installer, fetches the newest version (shares only the updater settings)
        |
crates/app_engine Sessions, settings, command table  (docs/COMMANDS.md)
        |
  siren_engine   sphinx_engine   vulcan_engine   cerberus_engine   lethe_engine   veritas_engine   mercury_engine   phoenix_engine
        |
  content_engine (drawing, fonts)   apollo_engine (PDFium)   atlas_engine (editing, undo)
        |
  argus_engine (lengths, areas, angles, snapping, printed boxes and lines)
  core_engine (geometry, colour, errors)

  platform_engine   every call into the operating system, behind traits
```

Rules
1. Dependencies point downwards only. Feature crates do not depend on each other or on `app_engine`.
2. Only `platform_engine` calls Win32, and `cerberus_engine` for the Windows certificate store.
   Every OS service is a trait with a Windows implementation and a portable fallback that returns `Error::Unsupported`
   or something useful. Porting = implementing those traits + adding a PDFium library + a Tauri bundle target.
3. Feature crates take `&lopdf::Document` to read and `&mut atlas_engine::Tx` to change. They never see files being edited in place.
   `Tx` records changes, which gives undo and signature-safe incremental saves for free.
   Use `WorkingDoc::rewrite(.., purge = true)` only when old content must be unrecoverable.
   For parts of pages, `draft` and `adopt` do the same without rewriting the file: `bytes()` leaves
   out what was destroyed, `display_bytes()` still has it and is for drawing only.
4. Anything visible is drawn with `content_engine::Canvas`, so Unicode fallback and resources work everywhere.
5. Command handlers in `app_engine/src/commands/*.rs` are thin: parse, check `Permission`, call the crate, return.
6. Error messages are written for the person using the app.
7. No network access except: updater (shell), the installer in `apps/setup`, RFC 3161 timestamps, the certificates and revocation lists that
   `cerberus_engine/src/lasting.rs` fetches from issuers when the user asks for it, and links the user clicks. No telemetry.
   Each of them asks `core_engine::net::check` right before it connects, which fails in lockdown (the setting `lockdown`).
   Anything new that goes online must do the same. The web view itself never needs the network, so `additionalBrowserArgs`
   in `tauri.conf.json` keeps it off in every mode.

8. Everything Feiye keeps is in one folder, `Paths::folder`: `settings.json` and `data/`. On Windows that is where `Feiye.exe` is, unless that folder belongs to another account.
   A new setting gets a place in `SECTIONS` in `app_engine/src/settings.rs`. The registry is only written by `windows/hooks.nsh`,
   which also has to remove whatever it writes. `platform_engine/src/policy.rs` reads what an administrator has fixed, and `fixed` in
   `settings.rs` lists what can be: such a setting wins over the file and is never saved into it.

Tests: `cargo test`. Fixtures come from `scripts/make-fixtures.py`.

## Layout on whole pixels

Windows scales by 125%, 150% and 175%, where a CSS pixel is not a whole number of physical ones. A control that lands between two pixels looks blurred, or half a pixel off beside its neighbour. The rules that prevent it:

- Sizes and gaps are multiples of 4, which are whole at every scale. Bars, rails and panels are defined once, at the top of `index.css`. A box inside another differs from it by a multiple of 8, so both margins are whole too.
- Borders are one physical line, `--hair`. The grid adds it to the size of a bar instead of taking it from the content.
- Widths that come from text use the `w-words` utility, which rounds up.
- What is centred uses `centre-line` in bars, `useCentred` for dialogs, `useMiddle` for blocks and `snapInside` for pages, all from `lib/pixels.ts`.
- Lists in panels and dialogs scroll in a `ScrollArea`, whose bar takes no room.

`npm run test:align` measures all of this and names whatever is off.

How it got fast, what was measured and where the floor is: [SPEED.md](SPEED.md).
