# Acrobat parity: viewing, organizing, compare, optimize, OCR, create, export

**Provenance.** `[S#]` = supported by a source listed at the end, read as *search-engine extracts*: helpx.adobe.com was blocked by this environment's network, so no page was read in full. **Everything without a tag is from memory** (Acrobat DC/XI-era dialogs), including all "Implementation note" text. Exact defaults and labels drift between versions; treat untagged defaults as our starting defaults, not as proven parity.

**Verdicts.** `KEEP-1` core, `KEEP-2` full-featured release, `KEEP-3` niche/later, `SKIP` bloat, AI, cloud, telemetry or obsolete.

## 1. Page display, zoom, window

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Page layout | Single Page View; Enable Scrolling (= Single Page Continuous); Two Page View; Two Page Scrolling | KEEP-1 | Maps to catalog `/PageLayout`: SinglePage, OneColumn, TwoPageLeft/Right, TwoColumnLeft/Right |
| Layout modifiers | Show Gaps Between Pages (on); Show Cover Page in Two Page View (off) | KEEP-1 | Cover page = the `...Right` layouts (odd pages on the right) |
| Zoom modes | Actual Size (100%); Zoom to Page Level/Fit Page [S1]; Fit Width [S1]; Fit Height; Fit Visible; Zoom To... | KEEP-1 | Fit Visible fits the content bounding box, not the page box. Fit modes are sticky: recompute on resize and per page |
| Zoom presets | 10, 25, 50, 75, 100, 125, 150, 200, 400, 800, 1600, 2400, 3200, 6400% | KEEP-1 | Max 6400%. Render tiles, never a whole-page bitmap, at high zoom |
| Zoom tools | Marquee Zoom; Dynamic Zoom (drag up/down); Pan & Zoom window [S1]; Loupe [S1] | KEEP-1 marquee, KEEP-2 rest | Loupe is an independent high-res render of a small rect; Pan & Zoom is a thumbnail with a draggable viewport box |
| Wheel | Ctrl+wheel zooms; pref "Make Hand tool use mouse-wheel zooming" | KEEP-1 | Anchor zoom at the cursor |
| Rotate view | Clockwise / Counterclockwise, 90 degrees | KEEP-1 | **View-only, not saved.** Must be distinct in the UI from Organize > Rotate, which writes `/Rotate` |
| Read Mode | Hides toolbars/panels; floating bar with page, zoom, print, save | KEEP-1 | |
| Full Screen | Prefs: current document only; fill screen with one page at a time (on); alert when document requests full screen (on); monitor choice; Escape exits (on); show nav bar; left click forward / right click back (on); loop after last page; advance every N s (off); background colour (black); default/ignore transitions; cursor Always Visible / Always Hidden / Hidden After Delay (default) | KEEP-1, transitions KEEP-3 | Page transitions live in page `/Trans`, durations in `/Dur`. Always confirm document-requested full screen (spoofing risk) |
| Split views | Window > Split (2 panes); Spreadsheet Split (4); New Window (same file); Tile / Cascade. Split zoom acts on the active pane only; Spreadsheet Split zooms all four [S1] | KEEP-2 | Spreadsheet Split also links scroll by row/column. Needs a per-pane viewport state separate from document state |
| Automatically Scroll | Up/Down change speed, 0-9 set speed, minus reverses, Esc stops | KEEP-2 | |
| Tabs | Documents as tabs (on); drag a tab out to a new window; reopen tabs on start | KEEP-1 | |
| Restore view | Pref "Restore last view settings when reopening documents" (off) | KEEP-1, **default on** | Key by file `/ID`, falling back to path hash; store locally only |
| Rendering prefs | Default Layout (Automatic); Default Zoom (Automatic); resolution system/custom PPI; smooth text (LCD); smooth line art [S2]; smooth images; use local fonts; enhance thin lines; page cache; smooth zooming [S2]; Use Overprint Preview (Only for PDF/X); show art/trim/bleed boxes; show transparency grid; logical page numbers [S2] | KEEP-2 | Automatic = honour the document's initial view, then fall back to app default. "Enhance thin lines" matters for CAD |
| Display theme | System; Light; Dark | KEEP-1 | |
| Page recolour | Accessibility > Replace Document Colors: Windows scheme / High-Contrast combinations / Custom page background + text [S3]; only change black text; change line art too | KEEP-1 | "Dark theme" does not recolour pages in Acrobat. Offer invert/sepia page modes as a post-raster filter; leave images alone if feasible |
| Properties > Initial View | Navigation tab: Page Only, Bookmarks, Pages, Attachments, Layers + Page; layout; magnification; open to page; window: resize to page, center, open full screen; show File Name / Document Title; hide menu bar / tool bars / window controls. Sets window size, page, zoom, panels [S4] | KEEP-2 | `/PageMode`, `/ViewerPreferences`, `/OpenAction`. Honour page/zoom/panel; ignore requests to hide our menu bar |
| Home hub, cloud storage tabs, share/review links, Liquid Mode, AI Assistant, generative summary, promos, sign-in, usage reporting | n/a | SKIP | |

## 2. Navigation, panels, selection

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Go to | First, Previous, Next, Last, Page...; Previous View / Next View | KEEP-1 | View history stores page + scroll + zoom, not only page number |
| Page box | Shows label and position, e.g. "iv (4 of 120)" | KEEP-1 | Accept label first, then physical number |
| Thumbnails | Enlarge/Reduce; drag to move, Ctrl+drag to copy, drag between documents; viewport rectangle; context menu holds all page operations | KEEP-1 | Virtualise the list; render low priority and cancellable |
| Bookmarks | New; Rename; Delete; Set Bookmark Destination; Go to; Cut/Paste/Paste under selected; Wrap long; Expand/Collapse top level; Expand Current; Text Size S/M/L; Hide After Use; New Bookmarks from Structure; Properties: style Plain/Bold/Italic/Bold Italic, colour; actions | KEEP-1 view, KEEP-2 edit | New bookmark takes selected text as its name and current view as destination |
| Layers | Toggle eye; Reset to Initial Visibility; List layers for all/visible pages; Import as layer; Merge; Flatten; Properties: intent View/Reference, default state, visibility/print/export state (never/always/when visible), locked | KEEP-1 toggle, KEEP-3 edit | OCG `/OCProperties`, including OCMD and `/VE`. Print state may differ from screen state |
| Attachments | Open; Save; Add; Delete; Edit Description; Search Attachments; sort by name/modified/size | KEEP-1 | Two sources: `/EmbeddedFiles` name tree and FileAttachment annotations. Never auto-run; block executables (Acrobat also blacklists exe, etc.) |
| Destinations, Tags, Order, Content, Model Tree panels | Advanced panels | KEEP-3 Destinations/Tags, SKIP Model Tree | |
| Article threads | Follow with Hand tool; Read Article; create box chains with title, subject, author, keywords | KEEP-3 (read only) | Catalog `/Threads`, page `/B`. Very rare |
| Links | Follow; weblink warning with Allow/Block; Ctrl+click opens a linked PDF in a new window | KEEP-1 | Show the target URL and confirm. No network fetch without a click |
| Select tool | Text, column (Alt+drag), Select All, Copy, Copy With Formatting, copy as table | KEEP-1 | |
| Snapshot | Edit > Take a Snapshot; drag or click for whole view; pref fixed snapshot resolution (off; 72 ppi) | KEEP-1 | Re-render the rect at chosen DPI rather than screen-grab. Add save-to-PNG |

## 3. Search

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Find bar | Whole words only; Case-Sensitive; Include Bookmarks; Include Comments; previous/next; Replace with | KEEP-1 (Replace KEEP-3) | Normalise ligatures, soft hyphens, line-break hyphens and NFKC before matching, keeping a map to glyph boxes |
| Advanced Search: where | Current document; All PDF documents in <folder>; or Select Index | KEEP-1 file and folder, SKIP index (`.pdx`) | Run folder search in a worker pool with streamed results |
| Basic criteria | Whole words only; Case-Sensitive; Include Bookmarks; Include Comments [S5] | KEEP-1 | |
| "Return results containing" | Match Exact word or phrase; Match Any of the words; Match All of the words; Boolean query. Exact/All/Boolean options apply to multi-file or index searches only [S5] | KEEP-2 | We can lift that limit to the current file too. Boolean: AND, OR, NOT, parentheses [S5][S6] |
| Extra options | Proximity [S5]; Stemming [S5]; Include Attachments; Ignore Asian Character Width; ignore diacritics and accents; look in document properties | KEEP-2, stemming KEEP-3 | Proximity: only with All-of-the-words, default range 900 words. Stemming disables wildcards [S5] and does not combine with whole-word/case-sensitive |
| Additional criteria (up to 3) | Date Created, Date Modified, Author, Title, Subject, Filename, Keywords, Bookmarks, Comments, JPEG Images, XMP Metadata, Object Data; contains / does not contain; dates: before, after, exactly, not | KEEP-3 | |
| Results | Collapse file paths; sort by Relevance, Date Modified, Filename, Location; save as PDF or CSV | KEEP-2 | |

## 4. Rulers, grids, guides, measuring

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Rulers & Grids menu | Grid, Snap to Grid [S7], Rulers, Guides, Cursor Coordinates, Line Weights | KEEP-1 | |
| Units & Guides prefs | Page & ruler units: points, millimeters, inches, picas, centimeters. Grid: width/height between lines 1 in, offset 0, subdivisions 3, colour [S7]; guide colour | KEEP-2 | Honour `/UserUnit` in every size and measurement |
| Guides | Drag from ruler, or double-click a ruler [S7]; Move/Clear on page/Clear all | KEEP-2 | Session-only data, not written to the PDF |
| Measure | Distance (two points), Perimeter (multi-point), Area (closed polygon) [S7]; Shift constrains to 45 degrees | KEEP-1 | |
| Snaps | Paths, Endpoints, Midpoints, Intersections [S7]; Snap Sensitivity and hint colour in Measuring (2D) prefs | KEEP-2 | Needs vector-path extraction and a spatial index per page |
| Measure context menu | Change Scale Ratio (e.g. 1 in = 10 ft) [S7: only in the XI guide]; Turn Ortho On/Off; Enable Measurement Markup; Snap; Export Measurement Markup To Excel (actually CSV) [S7]; Preferences | KEEP-2 | Markup = Line/PolyLine/Polygon annotations with `/Measure` dictionary, `/IT` *Dimension. Add "calibrate from known length" |
| Info panel | Current value, delta X/Y, angle, scale ratio [S7]; annotation label; precision | KEEP-2 | Pre-fill scale from page `/VP` viewports |
| Geospatial and 3D measure | GeoPDF coordinates, 3D measurement | SKIP | Reader gates measuring on document rights [S7]; we should not |

## 5. Reflow, read aloud, accessibility

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Reflow | One column at window width, temporary view; zoom changes text size; no save | KEEP-2 | Use the structure tree when tagged, otherwise infer blocks. We can render reflow as HTML in the webview |
| Read Out Loud | Activate/Deactivate; This Page Only; To End of Document; Pause/Resume; Stop. Prefs: volume, voice, pitch 1-10, words/min, read form fields, reading order | KEEP-2 | Local Windows voices (SAPI/WinRT) behind a platform trait. No cloud voices |
| Reading order | Infer from document (recommended) [S3]; Left-to-right, top-to-bottom [S3]; Raw print stream; Override tagged order [S3]; visible pages only [S3] / whole document / large documents only | KEEP-3 | Our UI must also expose page text to screen readers: hidden text layer |
| Accessibility check/repair | Full Check, Quick Check, auto-tag, reading order tool | KEEP-3 check, SKIP cloud auto-tag | |

## 6. Organize pages

Page range controls everywhere: All / Selected / From-To or list (`1,3-5,10`) plus subset Even and Odd / Even only / Odd only, and orientation filter Landscape / Portrait / Both.

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Insert | From File; From Scanner; Blank Page; From Clipboard; From Web Page. Location Before/After; page First/Last/N | KEEP-1 (web page SKIP, scanner KEEP-3) | Blank page inherits neighbour's size |
| Extract | Page range; Delete pages after extracting (off); Extract pages as separate files (off) | KEEP-1 | Copy only reachable objects or outputs balloon; prune bookmarks, links, fields |
| Split | By number of pages, file size (MB), top-level bookmarks [S8]; Split Multiple Files | KEEP-1 | Size split is iterative: write, measure, back off. Add split by selected pages / ranges |
| Split output | Target folder: same as original (default) or specific [S9]; use bookmark names for file names [S9]; else label + separator + number, before/after original name; do not overwrite (on) | KEEP-1 | Sanitise Windows-reserved names. Acrobat forgets these settings [S9]; persist ours |
| Merge / Combine | Add files/folders/open files; reorder; choose pages per file; Options: Smaller, Default, Larger File Size; Always add bookmarks to Adobe PDF [S10]; PDF Portfolio; continue on error; delete source after | KEEP-1 (Portfolio create SKIP, open KEEP-2) | Resolve duplicate form field names by renaming, or values will sync across files. Merge page labels, layers, name trees |
| Replace | Replace range with range from another file | KEEP-1 | Replaces page *content only*: links, bookmarks and comments on the original remain |
| Rotate | Clockwise 90, Counterclockwise 90, 180; range | KEEP-1 | Set `/Rotate` (inheritable from parent node) |
| Delete, duplicate, reverse, move | Range; drag | KEEP-1 | All undoable: model edits as a page-list journal |
| Crop / Set Page Boxes | CropBox, ArtBox, TrimBox, BleedBox; Show All Boxes; Constrain Proportions; Remove White Margins; Set to Zero; Revert to Selection; Change Page Size: Fixed sizes / Custom W x H, Center, XOffset, YOffset; range [S11] | KEEP-1 | **Crop only hides content**; say so and offer "remove hidden content". Handle negative box origins and `/Rotate` |
| Page labels | Selected / From-To; Begin new section: style, prefix, start; Extend numbering used in preceding section [S12]. Styles: None; 1,2,3; i,ii,iii; I,II,III; a,b,c; A,B,C | KEEP-2 | Catalog `/PageLabels` number tree. Does not print on pages [S12]. After Z comes AA, BB (not AA, AB) |
| Header & footer | Six boxes (left/center/right); font, size, underline, colour; margins T/B 0.5 in, L/R 1 in; Insert Page Number; Insert Date; formats `1`, `1 of n`, `1/n`, `Page 1`, `Page 1 of n`, `Bates Number`; start page number; Appearance: shrink document to avoid overwriting; keep position/size constant when printing on different page sizes; saved settings; Add/Update/Remove; Apply to Multiple Files | KEEP-1 | Write as marked-content `/Artifact` with private `/PieceInfo` so Update/Remove works, including on Acrobat-made ones |
| Bates | Digits, start number, prefix, suffix [S13]; digits 3-15 (default 6); multiple files, reorder, append text before/after name, overwrite; log. Not available on protected files [S13] | KEEP-2 | Counter runs across files in listed order |
| Watermark | Source: Text (font, size, underline, colour, align) or File (page number, absolute scale); rotation -45/none/45/custom, opacity, Scale Relative To Target Page [S14]; behind/on top (default); Show when printing, Show when displaying on screen [S14]; keep constant position/size; vertical/horizontal distance from top/center/bottom, left/center/right; units; saved settings; multiple files | KEEP-1 | One shared Form XObject; an OCG gives the print/screen switches |
| Background | From colour or File; rotation, opacity, scale; same show switches; position; Update/Replace/Remove | KEEP-2 | Prepend to content stream; invisible behind scanned pages, so warn |
| Links, article boxes, page actions, open/close JavaScript | Page Properties: Tab Order, Actions | KEEP-3 tab order, SKIP JavaScript actions | Tab order: row, column, structure, unspecified |

## 7. Compare files

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Inputs | Old File, New File, swap, page range for each | KEEP-1 | |
| Settings | Reports, Spreadsheets, Magazine Layouts; Presentation Decks; Scanned Documents (older: Drawings or Illustrations); Compare Text Only [S15] | KEEP-2 | Two engines: token diff over extracted text for flowing documents, page-raster diff for drawings and scans |
| Results | Summary page first [S15], side-by-side, next/previous change, single-page/two-up; Filter: Text, Images, Annotations, Formatting, Headers/Footers, Background | KEEP-1 | Annotations, formatting and background are hidden by default [S15] |
| Display options | Colours and opacity for Replaced/Inserted/Deleted; sync scrolling; save report as PDF | KEEP-2 | Align pages (LCS on page fingerprints) before diffing, otherwise one inserted page flags everything |

## 8. Optimize and reduce size

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Reduce File Size | One step; older dialog: "Make compatible with" retain existing / Acrobat N; multiple files | KEEP-1 | Offer presets Screen, Balanced, Print. Keep the original if output is larger |
| Compress PDF (online), "High compression" | Cloud route | SKIP | |
| Audit Space Usage | Bytes and % by category (images, fonts, content streams, structure...) | KEEP-2 | Cheap to build and very useful |
| Optimizer: Images | Colour, grayscale, mono: downsample Off / Average / Subsampling / Bicubic; target ppi, "for images above"; compression: Retain, JPEG, JPEG2000, ZIP / mono JBIG2 (lossless or lossy [S16]), CCITT G3/G4, ZIP, Run Length; quality Minimum-Maximum; JPEG2000 tile size (256) [S16]; Optimize only if there is a reduction in size | KEEP-1 | Defaults: colour/gray Bicubic 150 above 225, JPEG Medium; mono 300 above 450. **Never use lossy JBIG2** (it can swap digits) |
| Optimizer: Fonts | Embedded list, unembed; subset; do not unembed | KEEP-2 subset, SKIP unembed | |
| Optimizer: Transparency | Flatten: raster/vector balance, line art/text ppi, gradient ppi, convert text/strokes to outlines, clip complex regions, preserve overprint | KEEP-3 | |
| Optimizer: Discard Objects | Form submission/import/reset actions; flatten form fields [S16]; all JavaScript actions [S16]; alternate images; embedded page thumbnails [S16]; document tags; convert smooth lines to curves; detect and merge image fragments; embedded print settings; embedded search index [S16]; bookmarks | KEEP-2 | Flattening destroys forms and tags removal kills accessibility: both off by default |
| Optimizer: Discard User Data | Comments, forms, multimedia; document information and metadata; private data of other apps [S16]; external cross-references [S16]; object data; file attachments; hidden layer content + flatten visible layers | KEEP-2 | Shares its engine with Sanitize |
| Optimizer: Clean Up | Object compression: leave / compress structure / remove compression / compress entire file; Flate for unencoded streams [S16]; Flate instead of LZW; invalid bookmarks; invalid links; unreferenced named destinations; optimize page content; fast web view [S16] | KEEP-2 | Object streams need PDF 1.5+ |
| Safety | Signed files | KEEP-1 | Any rewrite invalidates signatures. Block or save a copy |

## 9. OCR and scanned PDFs

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Recognize text | In This File / Multiple Files; page range; language | KEEP-1 | Engine behind a trait: Windows.Media.Ocr is built in and adds no size (language packs vary); Tesseract as optional download |
| Output | Searchable Image (invisible text, deskews); Searchable Image (Exact) (image untouched); Editable Text and Images (replaces bitmaps, ex-ClearScan) [S17] | KEEP-1 for the first two; Editable KEEP-3 | Text render mode 3 with a ToUnicode font, glyphs scaled to word boxes |
| Downsample To | 600 / 300 / 150 / 72 dpi; input over 600 dpi is reduced to 600 [S17] | KEEP-2 | 300 dpi is best; 150 slightly less accurate [S17]. Exact never downsamples |
| Skip rules | Pages that already have renderable text raise an error | KEEP-1 | Options: skip, force, or redo; do not fail the whole run |
| Correct Recognized Text | Review suspects one at a time: Accept / Not Text | KEEP-3 | |
| Enhance scan | Adaptive compression, JPEG2000/JPEG, JBIG2; quality slider; Deskew On/Off; Background removal Off/Low/Medium/High; Descreen [S17]; Text Sharpening Off/Low/Medium/High | KEEP-2: deskew, background, sharpen | Camera extras (dewarp, clean up shadow): KEEP-3 |
| Scan from device | WIA/TWAIN, presets, duplex, sheet size, append to file, 150-600 dpi | KEEP-3 | WIA only |

## 10. Create PDFs

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Images to PDF | BMP, GIF, JPEG, PNG, TIFF [S10]; JPEG2000, PCX; one file, multiple files, or merged | KEEP-1 | Embed original JPEG bytes unchanged. Page size from image DPI (72/96 fallback). Multi-page TIFF gives many pages. Apply EXIF orientation. Add WebP/HEIC |
| Our own page options | Fit to image / A4 / Letter; orientation; margins; fit or fill | KEEP-1 | Better than Acrobat, whose image import has almost none |
| Blank page, clipboard | Size options / image or text from clipboard | KEEP-1 | |
| Text, Markdown, HTML to PDF | Text: font, margins, page size | KEEP-3 | |
| Office files, web capture, PDFMaker plugins, virtual printer | Requires Office/drivers | SKIP | Windows already has Microsoft Print to PDF |

## 11. Export / Save As

| Feature | Exact options in Acrobat | Verdict | Implementation note |
|---|---|---|---|
| Save / Save As | Incremental save; Save As rewrites; autosave every 5 min; "Save As optimizes for Fast Web View" (on) | KEEP-1 | Write to a temp file then atomic replace. **Signed files must save incrementally** |
| Save as other | Reduced Size, Optimized, Certified, Reader Extended, Archivable PDF/A, Press-Ready PDF/X, more options | KEEP-1/2 (Reader Extended SKIP) | |
| JPEG | Grayscale and colour quality Minimum/Low/Medium/High/Maximum; Format Baseline (Standard) [S18], Baseline (Optimized), Progressive 3/4/5 scans; colour management; colour space; resolution | KEEP-1 | Expose quality as 1-100 |
| Colour space | Determine Automatically (default); Color: RGB; Color: CMYK; Grayscale; monochrome for PNG/TIFF [S18] | KEEP-1; CMYK KEEP-3 | CMYK needs ICC conversion |
| Resolution | Determine Automatically (default) or 72 to 2400 ppi; 2400 only suits small pages [S18] | KEEP-1 | Offer 72, 96, 150, 300, 600, 1200, custom. Show pixel size and cap memory: A4 at 2400 ppi is about 19,800 x 28,100 px, or 2.2 GB RGBA. Render in bands |
| PNG | Interlace None / Adam7; Filter None, Sub, Up, Average, Paeth, Adaptive | KEEP-1 | Expose transparency instead; default the filter to adaptive |
| TIFF | Monochrome CCITT G3/G4 (G4 default), ZIP, LZW, None; gray/colour LZW, ZIP, JPEG, None; LZW is the most compatible [S18]; byte order; resolution | KEEP-1 | Acrobat writes one file per page; offer **multi-page TIFF** |
| JPEG 2000 | Quality; tile size 256 | SKIP export, decode only | |
| Export all images | Format; prefix; exclude images smaller than a size limit | KEEP-1 | Pass original JPEG streams through; composite soft masks to PNG |
| Export selection | Selected text or image to file | KEEP-1 | |
| Our additions | SVG, WebP, page range, name template | KEEP-2 | |
| Word (.docx) | Retain Flowing Text (default) / Retain Page Layout; include comments, images; run OCR if needed; language | KEEP-2, labelled basic | No good Rust library: heuristic paragraphs, tables, images. Do not promise Acrobat fidelity |
| Excel (.xlsx) | Worksheet per table / per page / whole document; decimal and thousands separators | KEEP-3 | Also CSV |
| PowerPoint (.pptx) | Include comments; OCR | KEEP-3 | Practical route: one page image per slide, plus notes text |
| RTF, HTML, XML | HTML: single page or multiple by headings/bookmarks, include images, detect and remove headers/footers | KEEP-2 HTML, SKIP RTF/XML | |
| Text | Accessible text / plain text; encoding | KEEP-1 | UTF-8; layout-preserving and reading-order variants |
| PostScript / EPS | Font and colour output options | SKIP | |
| PDF/A | Levels 1a, 1b, 2a, 2b, 2u, 3a, 3b, 3u; via Apply PDF standards or Preflight "Analyze and Fix" [S19]; output intent sRGB / Dot Gain 20% / US Web Coated SWOP; create according to profile | KEEP-2: 2b first | Needs all fonts embedded, output intent, XMP, no JavaScript/encryption. Do not write a PDF/A claim unless checks pass; test with veraPDF in CI |
| PDF/X, PDF/E, PDF/VT | X-1a, X-3, X-4... [S19] | SKIP | Press workflow; recognise and view only |
| Cloud "Export PDF" conversion | n/a | SKIP | |

## 12. Default keyboard shortcuts (Windows)

From memory, except those marked. Search extracts confirmed only these. **Check against the live Adobe page [S20] before advertising "Acrobat-compatible".** `(?)` = lower confidence.

| Area | Command | Keys |
|---|---|---|
| File | Open / Save / Save As / Print | Ctrl+O / Ctrl+S / Shift+Ctrl+S / Ctrl+P |
| File | Close tab / Exit | Ctrl+W / Ctrl+Q |
| File | Document Properties / Preferences | Ctrl+D / Ctrl+K |
| File | Create PDF from file (Pro) | Ctrl+N |
| Tabs | Next / previous tab | Ctrl+Tab / Shift+Ctrl+Tab |
| Edit | Undo / Redo | Ctrl+Z / Shift+Ctrl+Z |
| Edit | Copy / Select all / Deselect all | Ctrl+C / Ctrl+A / Shift+Ctrl+A |
| Search | Find / Advanced Search | Ctrl+F / Shift+Ctrl+F [S5] |
| Search | Next / previous result | F3 or Ctrl+G / Shift+F3 or Shift+Ctrl+G |
| Navigate | Previous / next screen | Page Up / Page Down |
| Navigate | Previous / next page | Left or Ctrl+Page Up / Right or Ctrl+Page Down |
| Navigate | First / last page | Home or Shift+Ctrl+Page Up / End or Shift+Ctrl+Page Down |
| Navigate | Go to page | Shift+Ctrl+N |
| Navigate | Previous / next view | Alt+Left / Alt+Right |
| Zoom | In / Out / Zoom To | Ctrl+Plus / Ctrl+Minus / Ctrl+Y |
| Zoom | Fit Page / Actual Size / Fit Width / Fit Visible | Ctrl+0 [S20, old help] / Ctrl+1 / Ctrl+2 / Ctrl+3 |
| View | Reflow | Ctrl+4 |
| View | Rotate view clockwise / counterclockwise | Shift+Ctrl+Plus / Shift+Ctrl+Minus |
| View | Read Mode / Full Screen | Ctrl+H / Ctrl+L |
| View | Automatically Scroll | Shift+Ctrl+H |
| View | Rulers / Grid / Snap to Grid | Ctrl+R / Ctrl+U / Shift+Ctrl+U |
| View | Navigation pane / Tools pane | F4 / Shift+F4 |
| View | Open and focus navigation pane | Shift+Ctrl+F5 [S20, third party] |
| View | Toolbars / menu bar | F8 / F9 |
| View | Move focus between panes / reverse | F6 / Shift+F6 |
| Bookmarks | New bookmark | Ctrl+B |
| Pages | Insert from file / blank page | Shift+Ctrl+I / Shift+Ctrl+Q (?) |
| Pages | Delete / Rotate / Crop dialog | Shift+Ctrl+D / Shift+Ctrl+R / Shift+Ctrl+T (?) |
| Read aloud | Activate / page / to end | Shift+Ctrl+Y / Shift+Ctrl+V / Shift+Ctrl+B |
| Read aloud | Pause-resume / stop | Shift+Ctrl+C / Shift+Ctrl+E |
| Help | Help | F1 |

**Single-key tools are off by default**; enable with Preferences > General > "Use single key accelerators to access tools" [S20]: H Hand, V Select, Z Marquee Zoom, Shift+Z cycle zoom tools, C Crop, L Link, R Select Object, A Article, S Sticky Note, U Highlight, K Stamp, X Text Box, D drawing tools, J Attach File, B Measure, Y Redact. Always on: Space = temporary Hand; Ctrl+Space = temporary Zoom In.

**Webview caution:** WebView2 claims Ctrl+P, Ctrl+F, Ctrl+R, Ctrl+Plus/Minus/0, F3 and Alt+Left/Right as browser actions. Disable browser accelerator keys and built-in zoom, then handle them ourselves.

## Sources

Search extracts only (see Provenance).

- [S1] [Adjusting PDF views](https://helpx.adobe.com/acrobat/current/adjusting-pdf-views.html)
- [S2] [Enterprise Toolkit AVDisplay](https://www.adobe.com/devnet-docs/acrobatetk/tools/PrefRef/Windows/AVDisplay.html), [Acrobat XI manual](https://www.manualsdir.com/manuals/753828/adobe-acrobat-xi.html?page=33), [Reader 8 manual](https://www.manualslib.com/manual/393359/Adobe-Reader-8.html?page=31)
- [S3] [Reader accessibility features](https://helpx.adobe.com/reader/using/accessibility-features.html), [Reflow and accessibility](https://helpx.adobe.com/th_th/acrobat/current/reading-pdfs-reflow-accessibility-features.html)
- [S4] [PDF properties and metadata](https://helpx.adobe.com/acrobat/current/pdf-properties-metadata.html)
- [S5] [Searching PDFs](https://helpx.adobe.com/acrobat/current/searching-pdfs.html)
- [S6] [SDK: search and index essentials](https://opensource.adobe.com/dc-acrobat-sdk-docs/library/jsdevguide/JS_Dev_SearchIndexEssentials.html)
- [S7] [Grids, guides, measurements](https://helpx.adobe.com/acrobat/current/grids-guides-measurements-pdfs.html), [XI version](https://helpx.adobe.com/acrobat/11/using/grids-guides-measurements-pdfs.html), [Geospatial distance/area](https://helpx.adobe.com/au/acrobat/desktop/edit-documents/geospatial-pdfs/calculate-distance-area.html)
- [S8] [Split PDFs](https://helpx.adobe.com/acrobat/desktop/edit-documents/organize-pages/split-pdfs.html), [How to split PDF pages](https://www.adobe.com/acrobat/how-to/split-pdf-pages)
- [S9] [Missouri Courts guide](https://www.courts.mo.gov/file.jsp?id=36873), [UWSP guide](https://help.uwsp.edu/TDClient/66/Portal/KB/PrintArticle?ID=9153), [Settings not saved (community)](https://community.adobe.com/questions-9/possible-to-save-settings-in-output-settings-when-splitting-files-1234799)
- [S10] [Combine files](https://helpx.adobe.com/acrobat/current/merging-files-single-pdf.html), [Rearrange combined files](https://helpx.adobe.com/acrobat/desktop/edit-documents/combine-files/rearrange-combined-files.html), [Supported formats (web version; desktop list not confirmed)](https://helpx.adobe.com/acrobat-com/kb/supported-file-formats.html)
- [S11] [Crop PDF pages](https://helpx.adobe.com/acrobat/current/crop-pdf-pages.html) (Change Page Size sub-options are from memory)
- [S12] [Renumber pages](https://helpx.adobe.com/sg/acrobat/desktop/edit-documents/organize-pages/renumber-pages.html)
- [S13] [Add Bates numbering](https://helpx.adobe.com/acrobat/desktop/edit-documents/apply-bates-numbering/add-bates.html), [Headers and footers](https://helpx.adobe.com/acrobat/current/add-headers-footers-pdfs.html)
- [S14] [Add watermarks](https://helpx.adobe.com/acrobat/current/add-watermarks-pdfs.html)
- [S15] [Compare documents](https://helpx.adobe.com/acrobat/using/compare-documents.html), [community advice on document types](https://community.adobe.com/questions-9/how-can-i-compare-two-pdf-versions-and-identify-every-change-accurately-1655674)
- [S16] [PDF Optimizer settings](https://helpx.adobe.com/acrobat/desktop/create-documents/optimize-pdfs/pdf-optimizer-settings.html), [Optimizing PDFs](https://helpx.adobe.com/acrobat/current/optimizing-pdfs-acrobat-pro.html). The 150/225 pair appeared only as one user's settings in a [community thread](https://community.adobe.com/questions-9/cannot-replicate-previous-optimized-pdf-file-size-same-pages-same-images-1551787)
- [S17] [Scanned PDF settings](https://helpx.adobe.com/acrobat/desktop/create-documents/scan-documents-to-pdfs/scanned-pdf-settings.html), [Scan documents to PDF](https://helpx.adobe.com/acrobat/current/scan-documents-pdf.html)
- [S18] [File format options for PDF export](https://helpx.adobe.com/acrobat/current/file-format-options-pdf-export.html)
- [S19] [PDF/X, PDF/A, PDF/E files](https://helpx.adobe.com/acrobat/current/pdf-x-pdf-a-pdf.html) (level list from memory)
- [S20] [Keyboard shortcuts](https://helpx.adobe.com/acrobat/using/keyboard-shortcuts.html), [older shortcut list](https://www.scribd.com/doc/334826/Acrobat-Reader-Shortcuts), third-party [Make Tech Easier](https://maketecheasier.com/cheatsheet/adobe-acrobat-keyboard-shortcuts/)
