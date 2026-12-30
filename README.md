# Feiye 扉页

*Pronounced "faye". 扉页 (fēiyè) is Chinese for the title page of a book. 飞页, "flying page"*

A fast PDF viewer and editor for Windows, written in Rust. It covers what most people use Adobe Acrobat for, without accounts, tracking or background services.

Your documents never leave your computer. The app goes online only to get updates, which you can turn off, and for two things you ask for yourself: a timestamp when you sign with a certificate, and the proofs from the certificate's issuer that keep a signature checkable for years. **Lockdown Mode** (Settings menu) switches off even that: no updates, no timestamps, no proofs and no links opened in your browser until you turn it off.

**Private Mode** remembers no recent files, keeps no copies of unsaved work, and keeps what you copy out of the clipboard history of Windows and off your other devices. Windows itself may still list a file you opened from its own windows. **Hide from Screen Sharing** leaves Feiye out of screenshots, recordings and shared screens.

Documents cannot run scripts, start programs or contact servers in Feiye. Links ask first, and say so when they lead somewhere else than the page claims. Attachments keep the mark that Windows gives to files from the internet, and attached programs always get it. The app itself loads no code from network drives.

## What it does

| Area | Features |
|---|---|
| Read | Tabs, split view, thumbnails, bookmarks, layers, attachments, search with regular expressions in one file or a whole folder, reading aloud with the voices of Windows, one and two page views, dark and warm paper |
| Comment | Highlight, underline, strike, notes, text boxes, callouts, 22 typefaces that come with the app and those of the PC, pencil, eraser, shapes, clouds, stamps, attachments, replies and status, counting things on a plan |
| Fill and sign | Form filling with calculations and formats, check marks, dates in any common format, your saved name and address, drawn, typed or pictured signatures, all lined up exactly with the boxes and lines printed on the page, at the height you choose |
| Certificates | Signature fields, signing and certifying with a certificate, document timestamps, signature checks that show later changes, signatures that stay checkable after the certificate has expired |
| Edit | Page text and images, find and replace, links, bookmarks made from the headings, a contents page, headers, footers, watermarks, backgrounds, Bates numbers in one or many files, crop |
| Pages | Reorder, rotate, insert, delete, extract, split, merge, page labels, scanning, straightening of crooked scans |
| Forms | Create and change fields, import and export form data, the answers of many forms in one Excel or CSV table, flatten |
| Protect | AES-256 passwords and permissions, a password generator, locking to the certificates of certain people, protected copies, true redaction in one file or a whole folder, with reason codes, blur and pixelate, removal of metadata, a check for hidden text that only programs and AI read, and for links that lie |
| Convert | PDF 1.4 to 2.0, PDF/A, PNG, JPEG, TIFF, WebP, BMP, SVG, Word, RTF, HTML, Markdown, text, CSV, smaller files |
| Print shops | PDF/X-4 with the profile of the press, a preview of every ink with its amount under the pointer, a warning about too much ink |
| Accessibility | Tags for headings, lists, tables, pictures, links and fields, with language, title and descriptions |
| Print | Live preview, save ink, grayscale, fit, fill, actual size or any scale, paper as large as the page, several pages per sheet, booklets, posters, both sides |
| Also | Shortcuts for every command that can be changed and warn when two are the same, tool icons that can be dragged up, down and to the other side of the window, get unsaved work back after a crash, compare two versions, the same steps for many files at once, saved to run again, measure distances, areas and angles to scale, exactly from the drawing's own corners, text recognition using what Windows provides |

## Build it on Windows

You need [Node.js 22 or later](https://nodejs.org), [Rust](https://rustup.rs) and the Visual Studio C++ build tools. If you already build Tauri apps, you have them.

```powershell
node scripts/fetch-pdfium.mjs
cd apps/desktop
npm install
npm run tauri dev
```

To make the installer:

```powershell
npm run tauri build
```

It ends up in `target/release/bundle/nsis`.

## Turn on automatic updates

Do this once, after you have created the GitHub repository:

```powershell
node scripts/setup-updates.mjs OWNER/REPO
```

The script creates your signing key outside this folder and tells you which two secrets to add on GitHub. **Back up the key.** Without it, installed copies can never update again. Until you run the script, the app works normally and simply has no update channel.

The repository must be public for updates to reach people.

From then on `npm run tauri build` signs what it makes, so it needs the key as well: set `TAURI_SIGNING_PRIVATE_KEY` to the path of the file, and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` if it has a password.

## Publish a version

1. Change `version` in `apps/desktop/package.json` and in `Cargo.toml`, then commit.
2. Push it, wait for the tests on GitHub to pass, then open **Actions > Release** there and press **Run workflow**.

There is only ever one release, the universal installer. `feiye_setup_x64.exe` fetches whatever version is newest, checks its signature and starts it, so it never needs replacing and this link always works:

```
https://github.com/Spearfire/feiye/releases/latest/download/feiye_setup_x64.exe
```

The newest version itself lies in the branch `updates`, which the workflow fills. Installed copies fetch it quietly, offer it, and restart as the new version with the same documents open.
The installer is not signed with a Windows code signing certificate, so SmartScreen warns people the first time. Buying a certificate is the only cure.

## What it installs

Everything is in the folder you choose, `%LOCALAPPDATA%\Feiye` unless you pick another:

```
Feiye.exe
uninstall.exe
settings.json       every setting, in sections, plus recent files, certificates and printer settings
dependencies/       PDFium and the licenses
data/
  recovery/         copies of unsaved work
  engine/           copies of PDFium, so that pages are drawn side by side
  window/           what the web view keeps
```

You can edit `settings.json` while Feiye is closed. If it cannot be read, Feiye starts with its defaults and keeps your file as `settings.unreadable.json`. Every Windows account has its own settings: if the folder belongs to another account, or Feiye may not write to it, settings and data go to `%APPDATA%\app.feiye.viewer` instead.

The registry only holds what Windows asks for there: the PDF file type, **Open with**, default apps and the entry in **Installed apps**. Installing makes Feiye the PDF app as far as Windows lets a program do that; Windows asks you to confirm the rest. Uninstalling gives PDF files back to the app that had them and removes everything except `settings.json` and `data/recovery`. Tick **Also delete my settings and unsaved work** to remove those too.

## Settings for a whole company

An administrator can fix some settings for everyone on a PC. They are read from `HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Feiye`, which Group Policy and other management tools can fill. Feiye never writes there, and shows people that these settings are managed.

| Name | Type | What it fixes |
|---|---|---|
| `lockdown` | DWORD | 1 keeps Lockdown Mode on, 0 keeps it off |
| `private` | DWORD | 1 keeps Private Mode on, 0 keeps it off |
| `hide_screen` | DWORD | 1 keeps Feiye out of screenshots and shared screens |
| `update_check` | DWORD | 0 stops looking for updates, for those who distribute them on their own |
| `restore` | DWORD | Whether a document opens at the page it was last read at |
| `asked_default` | DWORD | 1 never asks to become the default PDF app |
| `timestamp_server` | String | The address of the timestamp server |
| `author` | String | The name on comments |

For example, in PowerShell as administrator:

```powershell
New-Item "HKLM:\SOFTWARE\Policies\Feiye" -Force
Set-ItemProperty "HKLM:\SOFTWARE\Policies\Feiye" lockdown 1 -Type DWord
```

## How it is put together

Each part is its own crate with one job. The eleven that do the work people see are named after gods and creatures of old stories, and the ones behind them after what they do. Only `platform_engine` and the window in `apps/desktop/src-tauri` know about the operating system, so porting means adding an implementation there.

```
crates/
  core_engine        shared types: colours, rectangles, errors
  atlas_engine       the open document, undo, saving
  apollo_engine      drawing pages, text, search (PDFium)
  content_engine     writing text, shapes and images into pages
  siren_engine       comments and drawings
  sphinx_engine      form fields
  vulcan_engine      pages, content, links, bookmarks, watermarks
  cerberus_engine    passwords, certificates, signatures
  lethe_engine       redaction, blur, metadata
  veritas_engine     text that programs read but people do not see, links that lie
  mercury_engine     export, import, file size, comparison, inks
  argus_engine       lengths, areas and angles, the only place where anything is measured
  phoenix_engine     print layout and preview, independent of the printer
  platform_engine    hardening, the clipboard, Windows printing, scanning, text recognition, color profiles, managed settings, shell
  app_engine         every command the interface can call
apps/
  desktop            the interface (React, shadcn/ui) and its Tauri window
  devserver          the same engine behind a browser tab, for development and tests
  setup              the small installer that fetches the newest version
```

More in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/COMMANDS.md](docs/COMMANDS.md) and [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md). The notes on which Acrobat features were kept or skipped, and why, are in [docs/research](docs/research).

## Tests

```powershell
cargo test
```

The interface tests drive the real app in a browser, `test:align` measures the layout: at five Windows display scales and window sizes from 940 × 600 to 2560 × 1440, every control has to sit on whole physical pixels, in line with its neighbours, and centred where it should be:

```powershell
cargo build -p devserver
cd apps/desktop
npm run build
npm run test:align
npm run test:ui
npm run test:editing
npm run test:features
npm run test:regressions
npm run test:workflows
```

They need a browser once: `npx playwright install chromium`. `test:workflows` checks the files Feiye writes with other programs: `qpdf`, Poppler, OpenSSL and `file` have to be installed. On Linux, `test:align` and `test:ui` need Tesseract.

## License

Copyright (C) 2026 Feiye contributors.

Feiye is free software under the [GNU General Public License, version 3](LICENSE). You may use, study, share and change it. If you distribute it or a changed version, you must pass on the source code under the same license. It comes with no warranty.

The libraries it uses keep their own licenses, listed in [THIRD_PARTY.md](THIRD_PARTY.md).
