# Third-party software

| Component | Used for | License |
|---|---|---|
| [PDFium](https://pdfium.googlesource.com/pdfium/), built by [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) | Drawing pages, text extraction | BSD-3-Clause and Apache-2.0. PDFium includes other libraries; their licenses are installed in the app's `licenses` folder |
| [shadcn/ui](https://ui.shadcn.com) | Interface components in `apps/desktop/src/components/ui` and `src/shadcn.css`: style "Mira", neutral theme, compiled from the registry at commit `7d685c2`. Modified: `sonner.tsx` takes the theme as a property; `dialog.tsx`, `command.tsx`, `tabs.tsx`, `item.tsx`, `card.tsx`, `input-group.tsx` and `scroll-area.tsx` have sizes and positions that land on whole physical pixels | MIT, Copyright (c) 2023 shadcn |
| [Radix UI](https://www.radix-ui.com) | Component behaviour | MIT |
| [Lucide](https://lucide.dev) | Icons | ISC |
| [Inter](https://rsms.me/inter/) | Interface typeface | SIL Open Font License 1.1 |
| Arimo, Caladea, Carlito, Caveat, Comic Neue, Cousine, Dancing Script, EB Garamond, Gelasio, Inter, Lato, Libre Baskerville, Lora, Montserrat, Open Sans, Oswald, Playfair Display, Poppins, Roboto, Roboto Mono, Source Code Pro, Source Sans 3, from [Google Fonts](https://github.com/google/fonts) | Typefaces for documents, in `apps/desktop/src-tauri/fonts`. Unchanged; a PDF gets only the characters it uses | SIL Open Font License 1.1. Each license is in `fonts/licenses` |
| [Tauri](https://tauri.app) | Window, installer, updater | MIT or Apache-2.0 |
| [ureq](https://github.com/algesten/ureq), [minisign-verify](https://github.com/jedisct1/rust-minisign-verify) | Fetching and checking the newest version in the small installer | MIT or Apache-2.0; MIT |
| [lopdf](https://github.com/J-F-Liu/lopdf) | Reading and writing PDF structure | MIT |
| [rustybuzz](https://github.com/harfbuzz/rustybuzz), [unicode-bidi](https://github.com/servo/unicode-bidi) | Joined and right-to-left scripts | MIT; MIT or Apache-2.0 |
| [React DayPicker](https://daypicker.dev), [date-fns](https://date-fns.org) | Calendar | MIT |
| [subsetter](https://github.com/typst/subsetter), [ttf-parser](https://github.com/harfbuzz/ttf-parser) | Embedding only the characters a PDF uses | MIT or Apache-2.0 |
| [react-resizable-panels](https://github.com/bvaughn/react-resizable-panels) | Split view | MIT |

The full lists are in `Cargo.lock` and `apps/desktop/package-lock.json`.
Feiye is not affiliated with Adobe. Acrobat is a trademark of Adobe.
