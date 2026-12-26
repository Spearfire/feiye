# Speed

Measured on 4 cores under Linux, in milliseconds, before and after the work that went into 0.4.0. Every
picture drawn is the same to the last bit; the benchmarks print checksums to prove it.

| In the window, click to sharp page | Book, 1000 p | Drawings, 20 p | Scans, 40 p |
| --- | --- | --- | --- |
| Next page | 113 → 9 | 205 → 8 | 125 → 7 |
| Zoom in | 169 → 37 | 326 → 190 | 170 → 89 |
| Zoom out | 100 → 22 | 87 → 43 | 89 → 20 |
| Jump to the last page | 128 → 41 | 286 → 156 | 132 → 55 |
| Highlight | 135 → 56 | 260 → 176 | 181 → 79 |
| Open | 186 → 157 | 222 → 233 | 151 → 126 |

| In the engine | Before | After |
| --- | --- | --- |
| Search 1000 pages | 1710 | 2 to 6 |
| Search 20 drawings | 86 | 0.2 |
| Export the text of 1000 pages | 6460 | 1300 |
| Show a page seen before | 7 to 72 | 0.6 to 1.4 |
| Undo | 14 to 78 | 1.5 to 4.6 |
| Add 5000 comments | 1480 | 277 |

## How

- `pool.rs`: PDFium does one thing at a time, so up to six copies of it work side by side.
- `index.rs`: the text of every page is read once, while the computer is idle. Searching no longer needs PDFium.
- `shelf.rs`, `unpack.ts`: pictures are kept and sent packed without loss, a tenth of the size for text.
- `ahead.rs`, `viewer.tsx`: the pages and zoom steps that are likely next are drawn before anyone asks.
- `working.rs`: undo knows which pages look like they did before.

If copies of PDFium cannot be made or loaded, one does all the work as it used to.

Memory, engine and window together: 1180 MB before and 940 after with the book, 1160 and 1360 with the
drawings. After four idle seconds all engines but one close what they had open.

## The floor

`bench/floor.c` runs PDFium with none of Feiye's code around it, on the same pages:

| Per page | Book | Paper | Drawings | Scans |
| --- | --- | --- | --- | --- |
| PDFium alone: read and draw | 6.1 | 12.5 | 75.3 | 34.0 |

A page nobody could foresee costs at least this. Feiye was already within a third of it for most files, so
the first page, a jump and a changed page cannot become many times faster without another PDF engine.
Four copies draw four pages in the time of one, never one page in a quarter of it. Copying one finished
picture takes 0.4 ms, which is the floor for a page that is ready. In the window a click cannot show
before the next frame, up to 16.7 ms at 60 Hz: turning a page is there now.

## Measure it

```sh
python3 bench/corpus.py samples    # makes the documents
cargo run --release -p feiye-app --example speed -- FILE.pdf
node bench/window.mjs FILE.pdf
cc -O2 bench/floor.c -o floor -ldl -lpthread && ./floor vendor/pdfium/linux-x64/lib/libpdfium.so FILE.pdf
```
