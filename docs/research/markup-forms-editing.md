# Markup, forms and content editing: Acrobat parity research

## Provenance: read this first

| Tag | Meaning |
|---|---|
| **[C n]** | Read directly in source code (PDFium, pdf.js, PDFBox); link *n* in Sources |
| **[S n]** | Vendor/community page *n*, seen **only as search-result extracts**. `helpx.adobe.com` was blocked from the research session, so no Adobe page was opened in full |
| **[M]** | From memory of ISO 32000 / Acrobat / the Acrobat JS reference. Not checked here |
| **[I]** | Our design inference or recommendation |

**An untagged cell is [M].** That covers most dictionary keys and most Acrobat default values. ISO 32000 and ISO 19444-1 were not opened. Before relying on an [M] default or an Acrobat-private convention, check it against a file saved by Acrobat.

Bit numbers are **1-based** as in the spec: bit *n* = `1 << (n-1)`.

## 1. Rules common to all annotations

| Topic | Rule |
|---|---|
| Base keys | `/Type/Annot /Subtype /Rect /P /NM` (unique id) `/M` (mod date) `/F /C /Contents /AP`. Markup adds `/T` (author) `/Subj /CreationDate /CA` (opacity) `/RC` (rich text) `/Popup /IRT /RT /IT` |
| `/C` length | 0 = transparent, 1 = Gray, 3 = RGB, 4 = CMYK |
| `/F` bits | 1 Invisible, 2 Hidden, 3 **Print**, 4 NoZoom, 5 NoRotate, 6 NoView, 7 ReadOnly, 8 Locked, 9 ToggleNoView, 10 LockedContents. Default for new markup: `4` (Print). Sticky note: `28` (Print+NoZoom+NoRotate) |
| Popup | Separate `/Popup` annot, `/Parent` → markup, `/Open` bool. Markup's `/Popup` points back. Add both to `/Annots` |
| Appearance | Always write `/AP/N`; many viewers draw nothing without it. PDF 2.0 requires appearance streams and deprecates `NeedAppearances` [S 9] |
| AP mapping | Transform `/BBox` by `/Matrix`, then scale/translate the resulting bounds onto `/Rect`. If `Rect` and `BBox` sizes differ, the art stretches |
| PDFium coverage | PDFium auto-generates AP **only** for Circle, FreeText, Highlight, Ink, Popup, Square, Squiggly, StrikeOut, Text, Underline [C 2]. **Line, Polygon, PolyLine, Caret, Stamp and FileAttachment get none, so we must write it** |
| Border | `/BS << /W /S /D >>`, `S` = S, D, B, I, U. Legacy `/Border [h v w [dash]]`. `/BS` wins |
| Cloud | `/BE << /S /C /I n >>`, `I` 0–2. On Square, Circle, Polygon. Set `/RD` so the scallops fit inside `Rect` |
| Cloud radius | Reverse-engineered from Acrobat AP: polygon/square `4*I + 0.5*W`, ellipse `4.75*I + 0.5*W` [C 6] |
| `/RD` | `[left bottom right top]` insets from `Rect` to the real shape. Square, Circle, Caret, FreeText |
| `/LE` values | None, Square, Circle, Diamond, OpenArrow, ClosedArrow, Butt, ROpenArrow, RClosedArrow, Slash. `[start end]` for Line/PolyLine; a **single name** for FreeText callout. `/IC` fills closed endings |
| Unknown data | Preserve unknown keys and private entries. Save incrementally so existing signatures stay valid |

### QuadPoints ordering quirk

| Source | Order |
|---|---|
| Spec text | Counter-clockwise: BL, BR, TR, TL |
| Acrobat in practice | **TL, TR, BL, BR** (a "Z") [S 1][C 4][C 5] |
| Others in the wild | BL BR TL TR, and TL TR BR BL [C 4] |

- **Write** TL, TR, BL, BR. **Read** order-agnostically: pdf.js normalises every quad to `minX,maxY maxX,maxY minX,minY maxX,minY` [C 4].
- min/max normalisation loses rotated-text quads. For rotated text, sort the four corners by angle around the centroid instead [I].
- Emit one quad per text line. Array length must be a multiple of 8.
- Do not reject quads that fall outside `Rect`: pdf.js deliberately tolerates this for markup, because producers get `Rect` wrong [C 4].

## 2. Comments and markup

### 2.1 Notes and text markup

| Feature | Acrobat options and defaults | Verdict | Implementation |
|---|---|---|---|
| Sticky note | Icon, colour, opacity, author, subject, locked. Icons: Check, Circle, Comment, Cross, Help, Insert, Key, New Paragraph, Note, Paragraph, Right Arrow, Right Pointer, Star, Up Arrow, Up-Left Arrow. Default Comment, yellow | KEEP | `/Text`, `/Name`, `/Open`. Spec only names Comment, Key, Note, Help, NewParagraph, Paragraph, Insert (default Note), so ship AP for all |
| Highlight | Colour, opacity; yellow. Drag over text, or area mode on scans | KEEP | `/Highlight` + QuadPoints. AP must use ExtGState **`/BM /Multiply`** in a transparency group [C 2][C 5], or text is hidden. Acrobat bows the ends by about ¼ of quad height [C 5]; optional |
| Underline | Colour, opacity; green | KEEP | `/Underline` |
| Squiggly | In Acrobat it is a *style of Underline* in Properties, not a tool | KEEP as a tool | `/Squiggly`. Acrobat's AP: a 10×12 zigzag tile `0 1 m 5 11 l 10 1 l`, scale x = h/40, y = h/72; line width 1 [C 7] |
| Strikeout | Colour, opacity; red | KEEP | `/StrikeOut` |
| Replace text | Strikes the selection; typed text goes in a linked pop-up [S 2]. | KEEP | **Two annots.** Primary `/Caret /IT /Replace` holds `/Contents`. Secondary `/StrikeOut /IT /StrikeOutTextEdit /IRT caret /RT /Group`. The strikeout replies to the caret, not the reverse [S 2]; exact names [M] |
| Insert text | Caret at insertion point, blue | KEEP | `/Caret`, no `IT`. `/Sy` = None or P (¶). `/RD` |
| Copy selected text into pop-up | Commenting preference; affects only comments made afterwards [S 3] | KEEP, off by default [I] | Fill `/Contents` from the text under the quads |
| Keep tool selected / make properties default | Pin on toolbar; right-click → Make Current Properties Default | KEEP | App settings, per tool |
| Audio comment | Record or attach WAV | SKIP | `/Sound` is deprecated in PDF 2.0. Preserve only |

### 2.2 Text boxes and drawing

| Feature | Acrobat options and defaults | Verdict | Implementation |
|---|---|---|---|
| Text box | Font, size, colour, alignment, fill, border, line style, opacity, B/I/U | KEEP | `/FreeText`; `/DA` required, `/Q` 0/1/2, `/DS` + `/RC` rich text. **`/C` is the background, not the text.** Text colour is in `DA`/`DS`; Acrobat takes border colour from `DA` |
| Typewriter ("Add text comment") | No border or fill | KEEP | `/IT /FreeTextTypeWriter`, `/BS/W 0`. Match case-insensitively: Acrobat writes `FreeTextTypewriter` |
| Callout | As text box plus line ending; movable knee | KEEP | `/IT /FreeTextCallout`, `/CL [tip knee box]` (6 numbers) or `[tip box]` (4). `/LE` name. `Rect` includes the leader, `/RD` marks the text box |
| Pencil / draw | Colour, width, opacity | KEEP | `/Ink`, `/InkList [[x y …] …]`, one sub-array per stroke. Round caps and joins. Smooth in AP, keep raw points. PDF 2.0 adds `/Path` |
| Eraser | Pencil strokes only | KEEP | Split sub-arrays at the hit; delete the annot when empty. Add an "erase whole stroke" mode [I] |
| Line | Start/end style, width, dash, colour, fill, opacity | KEEP | `/Line`, `/L [x1 y1 x2 y2]`, `/LE`, `/IC`. Leaders `/LL /LLE /LLO`. Caption `/Cap true`, `/CP` Inline or Top, `/CO` |
| Arrow | Line with an ending | KEEP | `/IT /LineArrow` |
| Rectangle, oval | Style includes Cloudy; Shift constrains | KEEP | `/Square`, `/Circle`; `/IC`, `/BE`, `/RD` |
| Polygon, connected lines | Double-click ends | KEEP | `/Polygon`, `/PolyLine`; `/Vertices`. PolyLine takes `LE` |
| Cloud | Two intensities in the UI (Cloudy 1, 2) | KEEP | `/Polygon /IT /PolygonCloud`, `/BE/I` 1 or 2 |
| Shape tool list | Adobe's current names: Line, Arrow, Rectangle, Circle, Connected lines, Draw [S 4] | – | – |
| Text inside shapes, images as comments | Paste clipboard image as stamp | KEEP image | `/Stamp` with image XObject in AP |

### 2.3 Stamps and attachments

| Feature | Acrobat options and defaults | Verdict | Implementation |
|---|---|---|---|
| Standard stamps | Categories: Dynamic, Sign Here, Standard Business, custom; favourites [S 5] | KEEP | `/Stamp`, `/Name`. Spec names: Approved, Experimental, NotApproved, AsIs, Expired, NotForPublicRelease, Confidential, Final, Sold, Departmental, ForComment, TopSecret, Draft, ForPublicRelease. Always embed AP |
| Dynamic stamps | Name, date, time from the system and Identity preferences [S 5] | KEEP natively [I] | Use templates with `{user} {date} {time} {filename}` tokens, resolved at placement and baked into AP. No JS engine needed |
| Adobe dynamic stamp files | PDF whose form fields have calculate scripts; guard `event.source.forReal`, name in `event.source.stampName`, target document in `event.source.source` [S 6]. Each stamp is a named page template; title = category; internal name `#…` for dynamic | Later | Import the page as a static stamp in v1 |
| Custom stamps | Acrobat accepts PDF, JPEG, BMP, AI, PSD, DWG/DWT; Reader PDF only [S 5] | KEEP PDF, PNG, JPEG, SVG. SKIP AI, PSD, DWG | PDF page → Form XObject. Keep aspect ratio; Shift or handle to rotate (bake into `/Matrix`) |
| File attachment | Icon Paperclip, Graph, PushPin, Tag; colour, opacity | KEEP | `/FileAttachment`, `/FS` → Filespec `/F /UF /EF`, `/Name` default PushPin. **Warn before opening executables; never auto-launch** |

### 2.4 Measuring

| Feature | Acrobat options and defaults | Verdict | Implementation |
|---|---|---|---|
| Distance / Perimeter / Area | Live info panel: value, deltas, scale ratio. Values are inserted as comments [S 7] | KEEP | Distance `/Line /IT /LineDimension`; perimeter `/PolyLine /IT /PolyLineDimension`; area `/Polygon /IT /PolygonDimension`. Result text in `/Contents` |
| Scale | Ratio and units, e.g. 3:2 [S 7] | KEEP, plus "calibrate from known length" [I] | `/Measure << /Type/Measure /Subtype/RL /R (1 in = 4 ft) /X /Y /D /A >>`. `X Y D A` are arrays of NumberFormat `<< /U (ft) /C factor /F /D /RD /RT >>`; `F` = D, F, R or T; `C` multiplies successively |
| Document scale | – | KEEP (read) | Page `/VP [ << /BBox /Name /Measure >> ]`. Use the **last** viewport containing the point |
| Snapping | Paths, endpoints, midpoints, intersections; sensitivity; hint colour; ortho lines [S 7][S 8] | KEEP | Page path geometry in an R-tree |
| Measurement markup on/off | On: lines saved in the PDF. Off: transient [S 7] | KEEP | – |
| Leaders and labels | Default leader length, offset from points, custom label [S 8] | KEEP | `/LL /LLO /LLE` |
| Export | "Export Measurement Markup To Excel" really writes **CSV** [S 8] | KEEP as CSV | – |
| Geospatial, 3D | – | SKIP | `/Subtype /GEO` preserve only |

### 2.5 Review workflow

| Feature | Acrobat options and defaults | Verdict | Implementation |
|---|---|---|---|
| Properties | Appearance / General (author, subject) / Review History; Locked; "Make Properties Default" | KEEP | `/T /Subj /F` bit 8 |
| Reply | Threaded | KEEP | A `/Text` with `/IRT` parent, `/RT /R` (default). `/RT /Group` = same logical comment, so show as **one** list item |
| Status | None, Accepted, Rejected, Cancelled, Completed | KEEP | **Not a key on the comment.** Add a hidden `/Text` with `/IRT`, `/State (Accepted) /StateModel (Review)`, `/T` user, `/F 30`. Each later change replies to that user's previous state annot. Latest per user wins. Never list these as replies |
| Checkmark | Personal tick; hidden by default in current builds until enabled in preferences [S 10] | KEEP | `/StateModel (Marked)`, `/State` Marked or Unmarked |
| Filter | Status, reviewer, type, colour; show/hide all [S 10] | KEEP, plus text search | View state only; never write to the file |
| Sort | Page, author, date, type, unread, colour [S 10] | KEEP | Unread is app-local state |
| Import/export | FDF or XFDF, all or selected; comments only [S 11] | KEEP | See §6. Match on `/NM` to update, not duplicate |
| Comment summary | New PDF. Layouts: document + comments with connector lines on separate pages / on single pages; comments only; document + comments with sequence numbers on separate pages. Sort, paper size, font size S/M/L, page range, include "no comments" pages | KEEP; also Markdown and CSV [I] | Default to comments only |
| Flatten | Hidden in Preflight ("Flatten annotations and form fields") or JS `flattenPages()` [S 12] | KEEP as a first-class command | Append AP as Form XObjects using §1 mapping, wrap old content in `q…Q`, drop annots. `FPDFPage_Flatten` with `FLAT_PRINT` or `FLAT_NORMALDISPLAY` [C 3]. Skip Hidden and Popup; ask about NoView/no-Print. Remove flattened fields from `/Fields` and `/CO`. **Warn: breaks signatures** |
| Shared review, @mentions, cloud links | – | SKIP | Cloud |
| AI summaries / assistant | – | SKIP | AI |

## 3. Fill & Sign

| Feature | Acrobat options and defaults | Verdict | Implementation |
|---|---|---|---|
| Place text | Size up/down, colour; spacing normal or **combed** [S 13] | KEEP | FreeText typewriter. Combed = per-character advance |
| Symbols | Cross, check, dot fill boxes; circle circles text; line strikes out [S 13] | KEEP | Vector stamps (`/Stamp`) snapped to detected boxes [I] |
| Signature, initials | Type, draw or image; saved for reuse [S 13]. One signature and one initials | KEEP; allow several [I] | Store locally, encrypted (Windows DPAPI). Trim, make white transparent. `/Stamp` with AP |
| Lock after save | Saved signature cannot be edited again [S 13] | KEEP as an option | Flatten the page on save |
| Auto-detect boxes and lines on flat pages | On by default | KEEP, heuristic | Vector rects and rules; no AI |
| Fill & Sign vs digital signature | Commonly confused | – | Fill & Sign is **only a picture**; no cryptography. Label it so in the UI |
| Acrobat's stored form | Private `ADBE_FillSign` marking; the name exists in third-party constants [S 14], how Acrobat writes it is unverified | – | Preserve |
| Request e-signatures, cloud signature sync | – | SKIP | Cloud (Acrobat Sign) |

## 4. AcroForm filling

### 4.1 Field model

| Item | Rule |
|---|---|
| Tree | `/AcroForm /Fields` → `/Kids`. Full name = `/T` joined with `.`; a kid without `/T` is a widget of its parent. A one-widget field is often merged into one dictionary |
| Inheritable | `FT V DV Ff MaxLen DA Q Opt` (`DA`, `Q` also fall back to AcroForm) |
| Types | `Tx` text; `Btn` checkbox, radio, push; `Ch` combo, list; `Sig` |
| Orphans | Widgets on pages but missing from `/Fields` are common. Scan page `/Annots` too [I] |
| XFA | `/AcroForm/XFA`. Hybrid: use the AcroForm and drop `/XFA` when saving edits, or Acrobat shows stale values. Dynamic XFA ("Please wait…" page): detect and explain; not supported |

| `Ff` bit | Applies to | Meaning |
|---|---|---|
| 1, 2, 3 | all | ReadOnly, Required, NoExport |
| 13, 14 | Tx | Multiline, Password (never write `V`) |
| 21 | Tx | FileSelect |
| 23, 24 | Tx | DoNotSpellCheck, DoNotScroll |
| 25 | Tx | Comb. Valid only with `MaxLen` and Multiline, Password, FileSelect off |
| 26 | Tx | RichText (`/RV`) |
| 15, 16, 17 | Btn | NoToggleToOff, Radio, Pushbutton. Checkbox = neither 16 nor 17 |
| **26** | Btn | RadiosInUnison: **same bit as RichText**, so test `FT` first |
| 18, 19, 20 | Ch | Combo, Edit, Sort (author-time only) |
| 22, 23, 27 | Ch | MultiSelect, DoNotSpellCheck, CommitOnSelChange |

Bits confirmed in [C 8].

### 4.2 Appearances

| Case | How to build |
|---|---|
| `NeedAppearances` | **Read**: if true, regenerate all widget AP. **Write**: generate AP ourselves and clear the flag; deprecated in 2.0 [S 9]. Leaving it true lets each viewer redraw differently and tends to cause Acrobat's "save changes?" prompt on close [I] |
| Text | `/Tx BMC q <clip> re W n BT <DA> … ET Q EMC`. Font resource from `/DA`, looked up in `/DR`. Keep background and border (`/MK /BG /BC`) outside `BMC…EMC` |
| Padding | Clip = BBox inset by `max(1, borderWidth)`; text box = that inset again by the same amount [C 9] |
| Auto size (`0 Tf`) | Single line: `min(width-fit, height-fit)`, height from cap height + descent. Multiline: 12, shrinking to 4 [C 9] |
| Multiline leading | Font **bounding-box height** × size, not size × 1.2 [C 9] |
| Baseline | `(clipHeight − capHeight) / 2`, adjusted so the descender fits [C 9] |
| Comb | `cell = width / MaxLen`; centre each glyph. `/BC` draws the dividers [S 15] |
| Listbox | Selection fill RGB 153,193,215 [C 9]. `/TI` = top index, `/I` = sorted selected indices |
| Fonts | `DA` fonts are often subsetted or WinAnsi only. If the value cannot be encoded, embed a Type0 fallback; do not write `?` |
| Rotation | `/MK /R` 0/90/180/270 → AP `/Matrix` |
| Formatted display | AP shows the *formatted* string; `/V` keeps the raw value |

**Checkbox and radio states**

| Step | Rule |
|---|---|
| States | `/AP/N << /Yes stream /Off stream >>`. The on-state name is **arbitrary**: it is the key that is not `Off`. Never assume `Yes`. `/Off` may be missing (draw nothing) |
| Checkbox set | Field `/V /<on>` **and** widget `/AS /<on>`; both `/Off` when cleared. Both are **names**, not strings. If `V` and `AS` disagree, pdf.js trusts `AS` [C 4] |
| Radio | Parent has `/V /<on>` and `Ff` bit 16; each kid has its own on-name. Set `/AS` on the match, `/Off` on the rest |
| Same on-name | Kids sharing a name toggle together when RadiosInUnison is set; otherwise only one kid is on |
| NoToggleToOff | Set: clicking the selected radio does nothing. Clear: it deselects |
| `/Opt` on buttons | Export values by kid index when on-names are just `0,1,2…` (duplicate or non-Latin values). Export `Opt[i]`, not the name |
| Build AP | `q BT /ZaDb size Tf … (4) Tj ET Q`. `/MK /CA` glyph: `4` check, `l` circle, `8` cross, `u` diamond, `n` square, `H` star. Also supply `/D` (pressed) with grey background |
| Choice `/Opt` | Entries are strings or `[export display]`. `/V` holds the **export** value; the AP shows the display value |

### 4.3 Scripts: event order and AF* semantics

Order on commit: `K` (keystroke, `willCommit=true`) → `V` validate → store value → `C` for every field in `/AcroForm/CO` order → `F` format (display only). Keys live in the field's `/AA`. Widget `/AA` adds `E X D U Fo Bl`. `event.rc=false` rejects the change.

**Recommendation [I]:** parse the AF* calls below with a small native evaluator, because Acrobat's own UI only writes these. For anything else, show "custom script not run" rather than a silently wrong number. Embed a sandboxed JS engine (no network, no file system, time limit) only as an optional later module.

| Function | Semantics [C 1][C 10] |
|---|---|
| `AFNumber_Format(nDec, sepStyle, negStyle, currStyle, strCurrency, bCurrencyPrepend)` | `currStyle` is **unused**. Empty stays empty. Exactly 6 arguments in PDFium |
| `sepStyle` | 0 `1,234.56`; 1 `1234.56`; 2 `1.234,56`; 3 `1234,56`; 4 `1'234.56`. PDFium applies 4 only in `AFPercent_Format`; its `AFNumber_Format` omits the apostrophe |
| `negStyle` | 0 minus; 1 **red with no minus sign**; 2 parentheses; 3 red + parentheses. Styles 1 and 3 reset text to black when not negative |
| `AFNumber_Keystroke(same)` | While typing: digits, one decimal mark (per `sepStyle`), one leading `-`. Commit: must parse as a number. Currency symbols and thousands separators are rejected as input |
| `AFPercent_Format(nDec, sepStyle, bPercentPrepend)` | **Multiplies by 100**: typing `5` shows `500%`. `nDec > 512` gives `%`. Empty: PDFium shows `0…%`, pdf.js shows `%` |
| `AFDate_FormatEx(fmt)` / `AFDate_KeystrokeEx(fmt)` | Validates on commit only; tolerant parse, then reformat. Tokens `d dd ddd dddd m mm mmm mmmm yy yyyy h hh H HH M MM s ss t tt`: **`m` month, `M` minute** |
| `AFDate_Format(i)` | Index: 0 m/d; 1 m/d/yy; 2 mm/dd/yy; 3 mm/yy; 4 d-mmm; 5 d-mmm-yy; 6 dd-mmm-yy; 7 yy-mm-dd; 8 mmm-yy; 9 mmmm-yy; 10 mmm d, yyyy; 11 mmmm d, yyyy; 12 m/d/yy h:MM tt; 13 m/d/yy HH:MM |
| `AFTime_Format(i)` | 0 HH:MM; 1 h:MM tt; 2 HH:MM:ss; 3 h:MM:ss tt |
| `AFSpecial_Format(i)` | 0 `99999` zip; 1 `99999-9999` zip+4; 2 phone, `(999) 999-9999` if ≥10 digits, else `999-9999`; 3 `999-99-9999` SSN |
| `AFSpecial_KeystrokeEx(mask)` | `9` digit, `A` letter, `O` alphanumeric, `X` any; anything else is a literal, auto-inserted while typing |
| `AFRange_Validate(bGT, nGT, bLT, nLT)` | Bounds are **inclusive** despite the names. Empty passes |
| `AFSimple_Calculate(fn, fields)` | `AVG SUM PRD MIN MAX`. `fields` = array or `"a, b"` string. A parent name includes all descendants. Rounds to 6 decimals |
| … its trap | Blank and non-numeric fields count as **0**: PRD and MIN become 0, and AVG divides by every field. Match this; users compare against Acrobat |
| `AFMergeChange(event)` | Value as it would be after the edit. `AFMakeNumber` treats `,` as `.`; on failure PDFium returns 0, pdf.js null |

"Simplified field notation" (Calculate tab) is stored as `/** BVCALC a*b EVCALC **/` followed by generated JS. Parse the BVCALC expression and ignore the JS.

### 4.4 Filling UI

| Feature | Acrobat options and defaults | Verdict | Implementation |
|---|---|---|---|
| Highlight fields | Field colour, required-field colour (border shown when highlighting is on or on submit), hover border [S 16]. Light blue / red | KEEP, on by default | Overlay only; never saved |
| Tab order | By row, by column, by structure, manual [S 17] | KEEP | Page `/Tabs` = R, C, S; PDF 2.0 adds A (annots order) and W (widgets). Missing: `/Annots` order. Row order follows `/ViewerPreferences/Direction` |
| Auto-complete | Remembers entries; list can be edited [S 16] | Optional, **off** | Privacy: never store password or comb fields |
| Calculate automatically | On | KEEP | – |
| Reset form | – | KEEP | `V := DV`, or remove `V`; buttons to `DV` or `Off`; then recalculate |
| Buttons / actions | See §5 | KEEP safe ones | Allow ResetForm, Named, GoTo, Hide. Confirm URI. SubmitForm: confirm and show the full destination. Block Launch |
| Usage rights | Reader-extended files (`/Perms/UR3`) | Handle | Any non-incremental change triggers an Acrobat error. Remove `UR3` on full save and tell the user |
| Certified files | – | Handle | `/DocMDP` P=1 no changes; 2 fill and sign; 3 also comment. `/FieldMDP`, `/Lock` make fields read-only |
| Import/export data | Export FDF, XFDF, XML, TXT; import tab-delimited [S 18] | KEEP FDF, XFDF, CSV, TXT, JSON | See §6 |
| Merge data files into spreadsheet | Many forms or data files → one table; output CSV per a community post [S 18] | KEEP | First row field names, one row per file |
| Response tracker, distribute, Adobe-hosted collection | – | SKIP | Cloud |

## 5. Form creation (Prepare Form)

| Feature | Acrobat options and defaults | Verdict | Implementation |
|---|---|---|---|
| Field types | Text, checkbox, radio, list box, dropdown, button, image, date, signature, barcode | KEEP all but barcode | Date = text + AFDate scripts. Image = push button with `/MK/TP 1` + `importIcon` script: handle natively |
| Auto-detect fields | On when opening Prepare Form | KEEP, heuristic | Lines and boxes; name from the nearest left or top text |
| General tab | Name, tooltip; Visible / Hidden / Visible but doesn't print / Hidden but printable [S 19]; orientation; Read Only, Required, Locked | KEEP | `/T`, `/TU`; `/F`: 4 / 2 / 0 / 36 (Print+NoView); `/MK/R`; `Ff`; Locked = `/F` bit 8 |
| Appearance tab | Border and fill colour, thickness, style solid, dashed, beveled, inset, underlined [S 19]; font, size Auto, colour | KEEP | `/MK /BC /BG`, `/BS`, `/DA` |
| Options: text | Alignment, default value, multi-line, scroll long text, rich text, limit characters, password, file selection, spell check, comb. **Comb is greyed out until the others are off** [S 15] | KEEP | `/Q /DV /MaxLen /Ff` |
| Options: checkbox, radio | Style, export value, checked by default; "Buttons with the same name and choice are selected in unison" | KEEP | §4.2; bit 26 |
| Options: choice | Item + export value, sort, allow custom text (combo), multiple selection (list), commit immediately | KEEP | `/Opt /Ff` |
| Options: button | Layout (label/icon positions), behaviour None, Push, Outline, Invert; Up, Down, Rollover states | KEEP | `/MK /CA /RC /AC /I /RI /IX /TP`; `/H` N, P, O, I; `/AP` N, D, R |
| Actions tab | Triggers: Mouse Up, Down, Enter, Exit, On Focus, On Blur | KEEP safe actions | `/A` (mouse up), `/AA` D, E, X, Fo, Bl |
| Format tab | None, Number, Percentage, Date, Time, Special, Custom | KEEP; Custom read-only | Writes the `K` and `F` AF* pair |
| Validate, Calculate | Range; sum, product, average, minimum, maximum; simplified notation; custom | KEEP; Custom read-only | `/AA/V`, `/AA/C`, and **add the field to `/AcroForm/CO`**, or it never recalculates |
| Calculation order | Drag list | KEEP | `/CO` |
| Layout | Align, centre, distribute, match size, multiple copies, duplicate across pages, set current default | KEEP | A copy with the **same name** shares its value: add a kid widget. A new name (`x.0`, `x.1`) is independent. Same name + different type is invalid |
| New form | – | KEEP | Create `/AcroForm << /Fields /DA (/Helv 0 Tf 0 g) /DR << /Font << /Helv /ZaDb >> >> >>` |
| Adobe templates, Sign fields, web forms | – | SKIP | Cloud |

## 6. Interchange formats

| Format | Key facts |
|---|---|
| FDF | `%FDF-1.2`; `/Root << /FDF << /F (file) /ID /Fields [<< /T /V /Kids >>] /Annots [ … /Page n ] >> >>`. `/Page` is **0-based**. Same object syntax as PDF, so reuse the parser. Checkbox `V` is a name |
| XFDF | `<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">` with `<f href>`, `<ids>`, `<fields><field name><value>`, `<annots>`. Standard: **ISO 19444-1:2019 (XFDF 3.0)** [S 20] |
| XFDF fields | Dotted names become **nested** `<field>` elements. Multi-select = several `<value>` |
| XFDF annots | Element = lower-case subtype. Attributes `page` (0-based), `rect`, `color="#RRGGBB"`, `flags="print,nozoom"`, `name` (NM), `title` (T), `subject`, `date`, `creationdate`, `opacity`, `inreplyto`, `replyType`, `state`, `statemodel`, `icon`, `IT`. Children `contents`, `contents-richtext`, `popup` |
| XFDF geometry | `coords` = QuadPoints, `fringe` = RD, `interior-color` = IC [S 21]. `start`, `end`, `head`, `tail`, `leaderLength`; `<vertices>x,y;x,y`; `<inklist><gesture>x,y;x,y`; `width`, `style`, `dashes`, `intensity` |
| XFDF stamps | AP travels as a base64 `<appearance>` encoding of the PDF objects as XML. Without it custom stamps lose their art, so prefer **FDF** when stamps are present |
| CSV | RFC 4180, UTF-8 **with BOM** for Excel. Prefix cells starting `= + - @` with `'` to stop formula injection; exempt plain numbers [I] |

XFDF details other than those tagged are [M]. An Adobe forum user reports `dashes` import failing [S 21], so test the round trip.

## 7. Content editing

PDF has no paragraphs, only positioned glyph runs. This is the riskiest area; ship in the tiers shown.

| Feature | Acrobat options and defaults | Verdict | Implementation |
|---|---|---|---|
| Add text | Font, size, colour, B/I/U, sub/superscript, alignment, bullets, line, paragraph and character spacing, horizontal scale | KEEP, tier 1 | Embed a Type0 subset + `/ToUnicode`. PDFium: `FPDFText_LoadFont`, `FPDFText_SetText`, `FPDFPage_InsertObject`, then **`FPDFPage_GenerateContent`** or nothing is saved [C 11] |
| Add image | Move, resize, crop, rotate, flip, align, arrange, replace [S 22] | KEEP, tier 1 | JPEG passes through as `DCTDecode`; alpha → `/SMask`. Flip = negative scale in `cm`. **Crop is only a clip path: the hidden pixels stay in the file** |
| Move, delete, arrange objects | As above | KEEP, tier 1 | Reorder in the content stream |
| Edit existing text in a line | Click in a box and type [S 22] | KEEP, tier 2 | Reuse the original font only if **every** new character has a glyph; else substitute the whole run and say so. Subsets rarely hold unused letters |
| Reflow paragraph | Groups lines into boxes; can restrict to single lines | KEEP, tier 3 | Cluster by baseline, leading, left edge |
| Find and replace text | – | KEEP, tier 2 | Text may span several `Tj`/`TJ` runs |
| Edit scanned text | OCR converts the page on edit | SKIP automatic conversion | Surprising and lossy. Offer explicit OCR |
| Shared XObjects | – | Handle | Editing a Form XObject used on many pages changes them all: copy on write |
| Links | Visible or invisible rectangle, line style, thickness, colour, highlight style; go to page view, open file, web page, custom [S 23]. Auto-create from URLs [S 23] | KEEP | `/Link`; `/A` or `/Dest`; `/H` N, I (default), O, P; `/Border [0 0 0]` for invisible. Default border is **1 pt visible**. Prefer named destinations [S 23]. Confirm external; block Launch |
| Header, footer | Font, margins, page and date tokens, page range, saved settings [S 24] | KEEP | Mark `/Artifact << /Type /Pagination /Subtype /Header >> BDC` so it can be found and removed |
| Watermark, background | Text or file, rotation, opacity, scale, behind / on top, show on screen / print, range | KEEP | As above, `/Subtype /Watermark`. Screen/print via an OCG with `/Usage` |
| Bates numbering | 3–15 digits, default 6; prefix, suffix, start number [S 24] | KEEP | Batch over files |
| Redaction | See the security research | KEEP | **Never use `/Square` as redaction.** Blur and pixelate must replace the pixels and remove the text beneath, not overlay them |
| AI edit, generate image, Adobe Express, Stock | – | SKIP | AI / cloud |

After any content edit: wrap existing content in `q…Q` before appending (unbalanced CTMs are common), account for page `/Rotate` and a non-zero CropBox origin, and warn that signatures will break.

## 8. Suggested build order [I]

1. Annotation model, AP writer for **all** subtypes, QuadPoints normaliser, incremental save.
2. Markup and drawing tools, comments list, replies, status, flatten.
3. Form fill with AP generation, native AF* evaluator, FDF/XFDF.
4. Fill & Sign, stamps, measuring.
5. Prepare Form; content editing tier 1, then 2; tier 3 last.

**Test set:** files saved by Acrobat with each comment type, Replace Text, status changes and dynamic stamps; radios with `/Opt`, shared on-names and missing `/Off`; rotated pages; CropBox offset; hybrid XFA; a certified form.

## Sources

**Code read directly [C]**
1. PDFium [`fxjs/cjs_publicmethods.cpp`](https://pdfium.googlesource.com/pdfium/+/main/fxjs/cjs_publicmethods.cpp)
2. PDFium [`cpdf_generateap.cpp`](https://pdfium.googlesource.com/pdfium/+/main/core/fpdfdoc/cpdf_generateap.cpp)
3. PDFium [`fpdf_flatten.h`](https://pdfium.googlesource.com/pdfium/+/main/public/fpdf_flatten.h)
4. pdf.js [`src/core/annotation.js`](https://github.com/mozilla/pdf.js/blob/master/src/core/annotation.js)
5. PDFBox [`PDHighlightAppearanceHandler`](https://github.com/apache/pdfbox/blob/trunk/pdfbox/src/main/java/org/apache/pdfbox/pdmodel/interactive/annotation/handlers/PDHighlightAppearanceHandler.java)
6. PDFBox [`CloudyBorder`](https://github.com/apache/pdfbox/blob/trunk/pdfbox/src/main/java/org/apache/pdfbox/pdmodel/interactive/annotation/handlers/CloudyBorder.java)
7. PDFBox [`PDSquigglyAppearanceHandler`](https://github.com/apache/pdfbox/blob/trunk/pdfbox/src/main/java/org/apache/pdfbox/pdmodel/interactive/annotation/handlers/PDSquigglyAppearanceHandler.java)
8. PDFium [`constants/form_flags.h`](https://pdfium.googlesource.com/pdfium/+/main/constants/form_flags.h)
9. PDFBox [`AppearanceGeneratorHelper`](https://github.com/apache/pdfbox/blob/trunk/pdfbox/src/main/java/org/apache/pdfbox/pdmodel/interactive/form/AppearanceGeneratorHelper.java) (its record of Acrobat behaviour)
10. pdf.js [`aform.js`](https://github.com/mozilla/pdf.js/blob/master/src/scripting_api/aform.js), [`scripting_utils.js`](https://github.com/mozilla/pdf.js/blob/master/src/shared/scripting_utils.js)
11. PDFium [`fpdf_edit.h`](https://pdfium.googlesource.com/pdfium/+/main/public/fpdf_edit.h)

**Seen as search extracts only [S]**
1. [QuadPoints: spec vs Acrobat](https://stackoverflow.com/questions/9855814/pdf-spec-vs-acrobat-creation-quadpoints)
2. [Mark up text with edits](https://helpx.adobe.com/acrobat/current/mark-text-edits.html); [caret/strikeout forum thread](https://community.adobe.com/t5/acrobat-discussions/place-a-caret-before-strikeout-and-copy-contents/td-p/14768170)
3. [Commenting PDFs (XI)](https://helpx.adobe.com/acrobat/11/using/commenting-pdfs.html)
4. [Add shapes and drawings](https://helpx.adobe.com/acrobat/desktop/share-and-review-documents/review-documents/add-shapes-drawings.html)
5. [Adding a stamp](https://helpx.adobe.com/acrobat/current/adding-stamp-pdf.html); [custom stamps](https://helpx.adobe.com/acrobat/desktop/share-and-review-documents/use-stamps/create-custom-stamps.html); [custom dynamic stamps](https://helpx.adobe.com/acrobat/desktop/share-and-review-documents/use-stamps/automate-date-time.html)
6. [Dynamic stamp secrets](https://acrobatusers.com/tutorials/dynamic_stamp_secrets/index.html); [event.source thread](https://community.adobe.com/t5/acrobat-sdk-discussions/dynamic-stamp-returning-null-for-event-source/m-p/9898406)
7. [Grids, guides, measurements](https://helpx.adobe.com/acrobat/current/grids-guides-measurements-pdfs.html); [distance and area](https://helpx.adobe.com/au/acrobat/desktop/edit-documents/geospatial-pdfs/calculate-distance-area.html)
8. [Measurements (XI)](https://helpx.adobe.com/acrobat/11/using/grids-guides-measurements-pdfs.html); [XI manual, Measuring](https://www.manualsdir.com/manuals/753828/adobe-acrobat-xi.html?page=83)
9. [ABCpdf NeedAppearances](https://www.websupergoo.com/helppdfnet/source/9-abcpdf.elements/12-interactive/1439-interactiveformelement/2-properties/02-entryneedappearances.htm); [PDFBOX-3356](https://issues-test.apache.org/jira/browse/PDFBOX-3356); [Poppler MR 1440](https://gitlab.freedesktop.org/poppler/poppler/-/merge_requests/1440)
10. [Managing comments](https://helpx.adobe.com/acrobat/current/comments.html); [View comments](https://helpx.adobe.com/acrobat/desktop/share-and-review-documents/manage-reviews/view-comments.html); [checked filter thread](https://community.adobe.com/t5/acrobat-discussions/adobe-comments-checked-unchecked-filter-no-longer-available/m-p/14823448)
11. [Importing and exporting comments](https://helpx.adobe.com/acrobat/current/importing-exporting-comments.html)
12. [Ways to flatten](https://community.adobe.com/t5/acrobat-discussions/all-the-different-ways-to-flatten/m-p/15235324)
13. [Fill & Sign, new experience](https://helpx.adobe.com/acrobat/using/fill-and-sign-pdf-new-experience.html); [desktop](https://helpx.adobe.com/gr_en/acrobat/desktop/work-with-pdf-forms/fill-sign-forms/fill-sign.html); [web](https://helpx.adobe.com/document-cloud/help/fill-and-sign.html)
14. [`ADBE_FillSign` constant](https://developer.mescius.com/document-solutions/dot-net-pdf-api/api/online/DS.Documents.Pdf/GrapeCity.Documents.Pdf.Spec.PdfName.Std.ADBE_FillSign.html)
15. [Field-specific properties](https://helpx.adobe.com/sg/acrobat/desktop/work-with-pdf-forms/customize-form-fields/field-properties.html); [comb conflict thread](https://community.adobe.com/t5/acrobat-sdk-discussions/programmatically-de-select-text-field-options/m-p/8758469)
16. [PDF forms basics](https://helpx.adobe.com/bg/acrobat/using/pdf-forms-basics.html)
17. [Set navigation](https://helpx.adobe.com/acrobat/desktop/work-with-pdf-forms/customize-form-fields/set-navigation.html) (row, structure and manual; column is [M])
18. [Collect and manage form data](https://helpx.adobe.com/acrobat/current/collecting-pdf-form-data.html); [CSV merge, forum](https://community.adobe.com/t5/acrobat-discussions/export-pdf-form-data-to-excel/m-p/12719544)
19. [Field general settings](https://helpx.adobe.com/au/acrobat/desktop/work-with-pdf-forms/customize-form-fields/field-settings.html)
20. [ISO 19444-1:2019](https://www.iso.org/standard/74272.html)
21. [HotPDF XFDF article](https://blog.loslab.com/en-us/hotpdf-component/hotpdf-xfdf-annotation-import-export-delphi.html); [XFDF dashes thread](https://community.adobe.com/t5/acrobat-discussions/any-xfdf-syntax-gurus/m-p/14705631)
22. [Edit PDF](https://helpx.adobe.com/acrobat/using/edit-pdf.html)
23. [Links and attachments](https://helpx.adobe.com/acrobat/current/links-attachments-pdfs.html); [format links](https://helpx.adobe.com/acrobat/desktop/edit-documents/use-links-and-attachments/format-links.html); [Illinois State guide](https://help.illinoisstate.edu/spaces/Accessibility/pages/79959261/Linking+Text+in+Adobe+Acrobat+Pro)
24. [Headers, footers, Bates](https://helpx.adobe.com/acrobat/current/add-headers-footers-pdfs.html); [Add Bates](https://helpx.adobe.com/acrobat/desktop/edit-documents/apply-bates-numbering/add-bates.html)
