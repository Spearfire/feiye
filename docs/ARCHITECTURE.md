# Architecture

```
apps/desktop      Tauri 2 shell + React/shadcn UI      (the only place that knows about windows and webviews)
apps/devserver    Same commands over localhost HTTP    (development and UI tests)
        |
crates/feiye-app        sessions, settings, command table (docs/COMMANDS.md)
        |
  feiye-annot  feiye-forms  feiye-edit  feiye-security  feiye-redact  feiye-convert  feiye-print
        |
  feiye-content (drawing, fonts)   feiye-render (PDFium)   feiye-doc (editing, undo)
        |
  feiye-core  (geometry, colour, errors)

  feiye-platform   every call into the operating system, behind traits
```

Rules
1. Dependencies point downwards only. Feature crates do not depend on each other or on `feiye-app`.
2. Only `feiye-platform` (and `feiye-print`'s backend, which goes through it) contains `#[cfg(windows)]` code or calls Win32.
   Every OS service is a trait with a Windows implementation and a portable fallback that returns `Error::Unsupported`
   or something useful. Porting = implementing those traits + adding a PDFium library + a Tauri bundle target.
3. Feature crates take `&lopdf::Document` to read and `&mut feiye_doc::Tx` to change. They never see files being edited in place.
   `Tx` records changes, which gives undo and signature-safe incremental saves for free.
   Use `WorkingDoc::rewrite(.., purge = true)` only when old content must be unrecoverable.
4. Anything visible is drawn with `feiye_content::Canvas`, so Unicode fallback and resources work everywhere.
5. Command handlers in `feiye-app/src/commands/*.rs` are thin: parse, check `Permission`, call the crate, return.
6. Error messages are written for the person using the app.
7. No network access except: updater (shell), RFC 3161 timestamps and links the user clicks. No telemetry.

Tests: `cargo test`. Fixtures come from `scripts/make-fixtures.py`.
