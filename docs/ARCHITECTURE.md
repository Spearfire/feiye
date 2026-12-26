# Architecture

```
apps/desktop      Tauri 2 shell + React/shadcn UI      (the only place that knows about windows and webviews)
apps/devserver    Same commands over localhost HTTP    (development and UI tests)
        |
crates/song-app        sessions, settings, command table (docs/COMMANDS.md)
        |
  song-annot  song-forms  song-edit  song-security  song-redact  song-convert  song-print
        |
  song-content (drawing, fonts)   song-render (PDFium)   song-doc (editing, undo)
        |
  song-core  (geometry, colour, errors)

  song-platform   every call into the operating system, behind traits
```

Rules
1. Dependencies point downwards only. Feature crates do not depend on each other or on `song-app`.
2. Only `song-platform` (and `song-print`'s backend, which goes through it) contains `#[cfg(windows)]` code or calls Win32.
   Every OS service is a trait with a Windows implementation and a portable fallback that returns `Error::Unsupported`
   or something useful. Porting = implementing those traits + adding a PDFium library + a Tauri bundle target.
3. Feature crates take `&lopdf::Document` to read and `&mut song_doc::Tx` to change. They never see files being edited in place.
   `Tx` records changes, which gives undo and signature-safe incremental saves for free.
   Use `WorkingDoc::rewrite(.., purge = true)` only when old content must be unrecoverable.
4. Anything visible is drawn with `song_content::Canvas`, so Unicode fallback and resources work everywhere.
5. Command handlers in `song-app/src/commands/*.rs` are thin: parse, check `Permission`, call the crate, return.
6. Error messages are written for the person using the app.
7. No network access except: updater (shell), RFC 3161 timestamps and links the user clicks. No telemetry.

Tests: `cargo test`. Fixtures come from `scripts/make-fixtures.py`.
