# Printing, Win32 GDI, Updater, Windows integration

Researched 2026-12-26 for Song PDF Viewer (Rust, Tauri 2, Windows first).

**Confidence tags**
- **[S]** read in a primary source: Microsoft or Tauri docs/source, fetched from their GitHub repos.
- **[A]** Adobe help or community content, seen only as search summaries. helpx.adobe.com was blocked in the research session, so exact wording is unverified.
- **[M]** from memory, no source found. Check against a real Acrobat or Windows machine before relying on it.
- **[D]** our own design decision or derivation.

**Defaults caveat:** Adobe documents almost no default values. Acrobat also remembers the last-used scaling between sessions ([A], [thread](https://community.adobe.com/t5/acrobat-reader-discussions/how-to-set-default-scaling-to-quot-actual-size-quot-in-print-dialog/td-p/11235429)). The "Default" columns give the Acrobat default where known, then **Ours**.

---

## 1. Print dialog

### 1.1 Top area

| Option | Values and default | Verdict | Implementation note |
|---|---|---|---|
| Printer | Installed printers. Default: system default printer [M] | KEEP | `EnumPrintersW` level 4, then `GetDefaultPrinterW` (§2.1) |
| Properties | Opens the driver's own sheet | KEEP | `DocumentPropertiesW` with `DM_IN_PROMPT`. Keep the returned DEVMODE bytes per printer and refresh our controls from them |
| Advanced | Opens Advanced Print Setup (§1.6) | KEEP, smaller | An expandable section, not a second modal |
| Copies | 1 up to the driver limit. Default 1 [M] | KEEP | §2.4 |
| Collate | On/off, enabled when copies > 1. Default on [M]. Ours: on | KEEP | §2.4 |
| Print in grayscale | Off [M] | KEEP | Convert to luma ourselves **and** set `dmColor=DMCOLOR_MONOCHROME`. Drivers may ignore `dmColor` [M] |
| Save ink/toner | Acrobat default unverified. Ours: off | KEEP | §1.7 |

### 1.2 Pages to print

| Option | Values and default | Verdict | Implementation note |
|---|---|---|---|
| All / Current / Pages | Default All [M]. Ranges use hyphens and commas, e.g. `1-3, 7` [A] | KEEP | Also accept `5-` and `-3` [D]. Accept page labels when the "logical page numbers" preference is on [A] |
| Selected pages / selected area | Offered when thumbnails or a snapshot are selected [M] | KEEP | Pass a page list, or a clip rectangle as the source box |
| Odd or even | All pages in range (default [M]) / Odd only / Even only [A] | KEEP | Filter by document page number, not position in the range [M] |
| Reverse pages | Off [M] | KEEP | Apply **before** imposition for Size and Multiple. Disable for Booklet [D] |
| Manual duplex helper | Not in Acrobat as one control. Adobe documents an even-then-odd recipe [A] | KEEP | Face-down printers: even pages reversed, add a blank if the count is odd, reload, then odd pages. Face-up printers: even, then odd reversed [A] |

Order of operations [D]: `range → odd/even → reverse → imposition → sheets → copies`.

### 1.3 Page sizing & handling: Size

| Option | Values and default | Verdict | Implementation note |
|---|---|---|---|
| Fit | Scales up or down to the paper [A] | KEEP | `s = min(Aw/W, Ah/H)`, where `A` is the **printable** area [M] |
| Actual size | No scaling; overflow is cropped [A] | KEEP | `s = 1`, centred on the **physical** page [D] |
| Shrink oversized pages | Large pages shrink, small ones are not enlarged [A]. Commonly reported as an initial choice, as is Fit. **Ours: default** | KEEP | `s = min(1, fit)` |
| Custom scale | Percent. Default 100; range 1–1000 [M] | KEEP | `s = pct/100` |
| Choose paper source by PDF page size | Uses the PDF page size, not page setup, to pick the tray [A]. Default off [M] | KEEP | Per sheet: match page size to `DC_PAPERSIZE` (±2 mm, either orientation), set `dmPaperSize` and `dmDefaultSource=DMBIN_FORMSOURCE`, then `ResetDC` |
| Use custom paper size when needed | Child of the row above [A]. Default off [M] | KEEP | `dmPaperSize=0` plus `dmPaperWidth/Length` in 0.1 mm [S]. Check `DC_MINEXTENT`/`DC_MAXEXTENT` first |

Source box: use CropBox, with `/Rotate` and `/UserUnit` applied, for every mode [M].

### 1.4 Poster and Multiple

| Option | Values and default | Verdict | Implementation note |
|---|---|---|---|
| Poster: Tile scale | Percent [A]. Default 100 [M] | KEEP | Formula in §3.2 |
| Poster: Overlap | Up to half the page's shortest side [A]. Default 0.005 in is a user report only | KEEP | Ours: 0.25 in so sheets can be glued. Also clamp to less than half the tile |
| Poster: Cut marks | Marks at tile corners, meant for use with Overlap [A]. Default off [M] | KEEP | Draw inside the printable area, or they get clipped (a [known complaint](https://community.adobe.com/t5/acrobat-discussions/cut-marks-on-poster-go-outside-bounds-of-a4-or-shrink-the-image/m-p/15138720)) |
| Poster: Labels | File name, date, page and tile, e.g. `Page 1 (1,1)` as (row, column) [A]. Default off [M] | KEEP | Reserve a strip of about 12 pt so it does not cover content |
| Poster: Tile only large pages | Tiles only pages larger than the paper; the rest print normally [A]. Default off [M] | KEEP | Compare the **scaled** size with the printable area, either orientation |
| Multiple: Pages per sheet | Presets 2, 4, 6, 9, 16 [M], or custom up to 99 [A]. Default 2 [M] | KEEP | Custom is columns × rows [M]. Set `DM_NUP`, `dmNup=DMNUP_ONEUP` so the system does not N-up again [S] |
| Multiple: Page order | Horizontal (default [M]), Horizontal Reversed, Vertical, Vertical Reversed [A] | KEEP | Formula in §3.3 |
| Multiple: Print page border | Draws the CropBox outline [A]. Default off [M] | KEEP | 0.5 pt black, drawn after content |
| Multiple: Auto-rotate pages within each sheet | Default on [M] | KEEP | Rotate a cell 90° when that gives a larger scale |

### 1.5 Booklet, duplex, orientation, comments

| Option | Values and default | Verdict | Implementation note |
|---|---|---|---|
| Booklet subset | Both sides / Front side only / Back side only [A]. Default Both sides [M] | KEEP | Front/back only = manual duplex. Disable "Both sides" when `DC_DUPLEX` is 0 |
| Sheets from / to | Default 1 to `ceil(n/4)`; Adobe says to leave it alone [A] | KEEP | Slice **sheets**, not pages |
| Binding | Left (default [M]), Right, Left (Tall), Right (Tall) [A] | KEEP | Right = RTL. Tall = folded along the paper's long side [A] |
| Booklet auto-rotate | Rotates pages for best fit [A]. Default on [M] | KEEP | As for Multiple |
| Print on both sides | Default from the driver [M]. Shown only if the printer supports it | KEEP | `DC_DUPLEX == 1` |
| Flip on long / short edge | Default long edge [M] | KEEP | Long = `DMDUP_VERTICAL`, short = `DMDUP_HORIZONTAL` [S]. Forced for Booklet (§3.1) |
| Orientation | Auto (default [M]) / Portrait / Landscape. Auto replaced "Auto-rotate and center" [A, community] | KEEP | Auto: choose per sheet the orientation with the larger fit scale |
| Comments & Forms | Document (content and form data, no comments or stamps) / Document and Markups / Document and Stamps / Form fields only (data, no page content) [A]. Default Document and Markups [M] | KEEP | Filter annotations by subtype. Always honour `/F`: skip Hidden, require Print [M]. "Form fields only" is for pre-printed stock, so pair it with Actual size |
| Summarize comments | Creates a separate printable PDF of comments [A] | KEEP, phase 2 | Generate a PDF, then print it |
| Print preview | Page n of m, with paper dimensions and zoom % [M] | KEEP | Use the same layout function as printing, at screen dpi |

### 1.6 Advanced Print Setup

Adobe says this dialog is available for PostScript **and** non-PostScript printers [A]; most panels below only matter for PostScript.

| Option | Values and default | Verdict | Implementation note |
|---|---|---|---|
| Print as image + dpi | Off, reverts after restart [A, third party]. Dropdown values and default dpi unconfirmed; probably 72/150/300/600/1200 with 300 [M] | KEEP | Our GDI path is **always** raster, so expose this as **Quality**: Draft 150 / Normal 300 / High 600 / Printer maximum |
| Marks: All, Trim, Bleed, Registration, Color bars, Page information | Off [M]. Unavailable if marks were already embedded [A, Acrobat XI manual] | KEEP trim, bleed, registration, page info. SKIP color bars | Trim follows TrimBox, bleed follows BleedBox. Marks need space outside the box; warn if the paper is too small |
| Marks: Style, Line weight | Style = app presets. Weight 0.125/0.25/0.5 pt, default 0.25 [M; 0.25 also in one user report] | SKIP style; fixed 0.25 pt | |
| Output: separations, screening, flatness, ink manager | Composite [M] | SKIP | Prepress and PostScript only |
| Output: simulate overprinting | Off [M] | SKIP | Revisit if the renderer supports it |
| Color management, K-only grays, black point | Printer or Acrobat manages colour [M] | SKIP | Send sRGB and let the driver convert |
| PostScript options (font policy, level, background correction) | Printer-specific [A] | SKIP | We emit bitmaps |
| Print to file | Off [M] | KEEP | "Save as PDF" of the imposed output is more useful than a raw spool file |
| Saved settings / presets | Save As / Delete [M] | KEEP | Named presets in JSON |

**PDF-supplied presets** [M, ISO 32000]. Seed the dialog from `/ViewerPreferences`: `PrintScaling` (`None` = Actual size), `Duplex`, `PickTrayByPDFSize`, `PrintPageRange`, `NumCopies`. Adobe confirms the Page Scaling preset exists under Properties > Advanced [A].

**Permissions** [M, ISO 32000]. Encrypted files: `/P` bit 3 allows printing. If bit 12 is clear, only low-resolution printing is allowed, so cap at 150 dpi.

### 1.7 What "Save ink/toner" really does

- An accepted Adobe Community answer says it is **Adobe LeanPrint built into the print pipeline: ICC colour management with special profiles that minimise ink use** ([thread](https://community.adobe.com/questions-9/adobe-dc-save-ink-toner-1244797)) [A].
- It is not a grayscale switch and does not reflow the page.
- Adobe's enterprise docs claim savings "may reach 15%" ([ETK](https://www.adobe.com/devnet-docs/acrobatetk/tools/Wizard/othersettings.html)) [A]. Users report washed-out output.
- Registry: `HKCU\Software\Adobe\<product>\<version>\AVGeneral\bPrintSaveToner`, 1 = on [A].
- Users report side effects: hidden layers printing and content going missing [A]. Ours must not change what is rendered, only colour.
- It is reported as unavailable on macOS [A]. Ours can be portable because it is a pixel transform.

**Our version** [D], per pixel after rendering, before grayscale:

1. Lighten: `c' = 255 - (255 - c) * k`. Strength presets `k` = 0.85 light, 0.70 medium, 0.50 strong.
2. Keep near-black text readable: below luma ~40, use a gentler `k` of 0.85, blending smoothly up to luma ~80 to avoid banding.
3. Optional: drop near-white backgrounds (all channels > 240) to pure white.

Implement as a 256-entry lookup table plus the luma blend. Show it in the preview.

---

## 2. Win32 GDI from Rust

### 2.1 Calls and traps

| Step | API | Notes |
|---|---|---|
| List printers | `EnumPrintersW(PRINTER_ENUM_LOCAL \| PRINTER_ENUM_CONNECTIONS, NULL, 4, …)` | Level 4 reads the registry and returns at once; other levels can block on the network [S]. Call twice (size, then data) |
| Capabilities | `DeviceCapabilitiesW(name, port, …)` | Returns -1 on failure [S]. Load on printer selection, off the UI thread, and cache |
| DEVMODE | `OpenPrinterW` + `DocumentPropertiesW` | §2.2 |
| DC | `CreateDCW("WINSPOOL", name, NULL, devmode)` | Use the printer name, not the driver name |
| Job | `StartDocW` → (`StartPage` → draw → `EndPage`)* → `EndDoc` | `StartDocW` > 0 is the spooler job ID [S], usable with `GetJob`/`SetJob` |
| Paper change | `ResetDCW` | **Only between `EndPage` and `StartPage`**, and it resets all DC attributes [S]. Cannot change printer or port [S] |
| Cancel | `AbortDoc` | Discards the whole spool job if it is still spooling [S] |

- Microsoft documents nearly all of these as **blocking calls** that should not run on a UI thread [S]. Run each job on one dedicated thread that owns the DC, and report progress over a Tauri channel.
- `DM_IN_PROMPT` needs an owner HWND, and the driver sheet pumps messages, so run it on a thread that can own UI [M].
- `windows` crate features [M]: `Win32_Graphics_Printing`, `Win32_Graphics_Gdi` and **`Win32_Storage_Xps`**. `StartDocW`, `EndDoc`, `AbortDoc`, `SetAbortProc` and `DeviceCapabilitiesW` live in the Xps module.
- Microsoft recommends the XPS Print API over GDI for new apps [S]. GDI is still the simpler choice for a raster pipeline [D]. Hide it behind a `PrintBackend` trait so CUPS can slot in.

### 2.2 DEVMODE merge

1. `DocumentPropertiesW(…, fMode=0)` returns the byte size. This exceeds `sizeof(DEVMODEW)` because of private driver data [S].
2. Allocate that many bytes, aligned (use `Vec<u64>`), and fill with `DM_OUT_BUFFER`.
3. Change public fields **and set the matching `dmFields` bit**. Fields without a bit are ignored [S].
4. Call again with `DM_IN_BUFFER | DM_OUT_BUFFER` so the driver validates and syncs its private data.
5. **Read the result back.** The driver may have refused a value.

Persist the raw blob per printer with `dmDriverVersion`. Discard it if the version or size changes, because stale private data can crash drivers.

| Field | Values |
|---|---|
| `dmOrientation` | `DMORIENT_PORTRAIT` 1, `DMORIENT_LANDSCAPE` 2 |
| `dmDuplex` | `DMDUP_SIMPLEX` 1, `DMDUP_VERTICAL` 2 (long edge), `DMDUP_HORIZONTAL` 3 (short edge) |
| `dmColor` | `DMCOLOR_MONOCHROME` 1, `DMCOLOR_COLOR` 2 |
| `dmCollate` | `DMCOLLATE_FALSE` 0, `DMCOLLATE_TRUE` 1 |
| `dmPrintQuality` | Positive = x dpi, with y in `dmYResolution`; negative = `DMRES_HIGH/MEDIUM/LOW/DRAFT` [S] |

Numeric constants above are [M]; the meanings are [S].

### 2.3 DeviceCapabilities [S]

| Query | Output |
|---|---|
| `DC_PAPERS` / `DC_PAPERNAMES` / `DC_PAPERSIZE` | WORD ids / 64-char names / POINT in **0.1 mm**, always portrait. Arrays are read as parallel [M] |
| `DC_BINS` / `DC_BINNAMES` | WORD ids / **24-char** names |
| `DC_MEDIATYPES` / `DC_MEDIATYPENAMES` | DWORD ids / 64-char names |
| `DC_ENUMRESOLUTIONS` | Pairs of LONG (x, y) dpi |
| `DC_DUPLEX`, `DC_COLLATE`, `DC_COLORDEVICE` | 1 if supported |
| `DC_COPIES` | Maximum copies |
| `DC_ORIENTATION` | 0, 90 or 270: rotation from portrait to landscape |

Name strings have **no NUL terminator** when they fill the whole field.

### 2.4 Copies and collate [D]

- If `DC_COPIES >= n`, and either collate is off or `DC_COLLATE == 1`: set `dmCopies = n` and `dmCollate`, and send the job once.
- Otherwise set `dmCopies = 1` and repeat pages ourselves. Never do both, or you get n² copies.
- With software copies and duplex, add a blank page after an odd-length copy so the next one starts on a new sheet.

### 2.5 Physical offset

GDI's origin (0,0) is the corner of the **printable** area. Query with `GetDeviceCaps` [S]:

- `PHYSICALWIDTH/HEIGHT`: full sheet, in device units
- `HORZRES/VERTRES`: printable area
- `PHYSICALOFFSETX/Y`: margin from sheet edge to printable area
- `LOGPIXELSX/Y`: dpi; x and y **may differ**

Call `SetViewportOrgEx(hdc, -PHYSICALOFFSETX, -PHYSICALOFFSETY)` so (0,0) is the sheet corner, then lay out in sheet coordinates. Repeat this and re-query all caps after every `ResetDC`.

### 2.6 Banded StretchDIBits

- A4 at 600 dpi in 24-bit is about 104 MB (4961 × 7016 × 3). Render and send bands of 256–512 rows instead.
- Format: 24-bit **BGR**, rows padded to 4 bytes, `biHeight` **negative** for top-down [S for the sign rule].
- Give each band its own DIB with `ySrc = 0`.
- Avoid seams from rounding: `y0 = round(i*H/n)`, `y1 = round((i+1)*H/n)`, height `= y1 - y0`.
- Render at device dpi for a 1:1 copy where possible. If the chosen quality is lower, call `SetStretchBltMode(HALFTONE)` and `SetBrushOrgEx`.
- Return 0 or `GDI_ERROR` means failure [S]. Skip all-white bands to shrink the spool file.
- Direct JPEG passthrough needs `CHECKJPEGFORMAT` first [S]. SKIP.

### 2.7 Cancel and errors [D]

- Share an `AtomicBool`. Check it before each band; if set, call `AbortDoc`, then `DeleteDC`, on the printing thread.
- `SetAbortProc` is optional with this design [M].
- `StartPage <= 0`, or a failed `EndPage`: call `AbortDoc` and surface `GetLastError`.
- "Microsoft Print to PDF" shows its own Save dialog from `StartDoc`; cancelling it looks like an error, so map `ERROR_CANCELLED` to a silent stop. Setting `DOCINFO.lpszOutput` skips the dialog [M].

---

## 3. Imposition formulas

The booklet and tile-count formulas were checked by script: every page appears once for 1–59 pages, and tile counts are minimal and cover the page.

### 3.1 Booklet

For `n` pages: `S = ceil(n/4)` sheets and `N = 4S`. Page numbers above `n` are blank. For sheet `s = 1..S`:

| Side | Left | Right |
|---|---|---|
| Front | `N - 2s + 2` | `2s - 1` |
| Back | `2s` | `N - 2s + 1` |

- Example, 8 pages: sheet 1 is 8\|1 and 2\|7; sheet 2 is 6\|3 and 4\|5.
- **Right binding:** swap left and right on **both** sides.
- **Left / Right:** landscape paper, so duplex must flip on the **short** edge.
- **Tall:** portrait paper split into two tall halves, so flip on the **long** edge.
- Wrong flip edge = every second page upside down, a common Acrobat complaint. Set it automatically and lock the control.
- Manual duplex: print all fronts, then all backs. Offer a "reverse back order" toggle, since stacking differs per printer.

### 3.2 Poster

`Wp, Hp` = page size × tile scale. `Pw, Ph` = printable area per sheet, minus any label strip. `O` = overlap. All in points.

- `cols = 1 if Wp <= Pw, else ceil((Wp - O) / (Pw - O))`
- `rows = 1 if Hp <= Ph, else ceil((Hp - O) / (Ph - O))`
- Require `O < min(Pw, Ph) / 2`
- Tile (r, c), zero-based, shows source origin `x = c*(Pw - O) - mx`, `y = r*(Ph - O) - my`
- Centring margin: `mx = (cols*Pw - (cols-1)*O - Wp) / 2`, and the same for `my`
- Orientation Auto: compute both orientations and keep the one with fewer sheets
- Cut marks sit `O/2` in from each **shared** tile edge
- Subtract a small epsilon before `ceil`, so exact fits such as A3 on two A4 do not gain an extra tile

### 3.3 N-up

Index `i` within a sheet, `C` columns, `R` rows:

| Order | Column | Row |
|---|---|---|
| Horizontal | `i % C` | `i / C` |
| Horizontal Reversed | `C - 1 - i % C` | `i / C` |
| Vertical | `i / R` | `i % R` |
| Vertical Reversed | `C - 1 - i / R` | `i % R` |

"Reversed" is right-to-left, not last-to-first [A].

---

## 4. Updater

Latest `tauri-plugin-updater` seen: 2.14.1 [S].

### 4.1 Config

| Key in `tauri.conf.json` | Value and default | Ours |
|---|---|---|
| `bundle.createUpdaterArtifacts` | `true` / `"v1Compatible"` | `true`. Without it no `.sig` is made |
| `plugins.updater.pubkey` | Key **content**, not a path | From `tauri signer generate` |
| `plugins.updater.endpoints` | URL array; HTTPS enforced in production; moves to the next only on a non-2xx status | `https://github.com/<owner>/<repo>/releases/latest/download/latest.json` |
| `plugins.updater.windows.installMode` | `passive` (default) / `basicUi` / `quiet` | `passive` |
| `plugins.updater.windows.installerArgs` | Array, default empty | Unset |
| `plugins.updater.requireSignedVersion` | Default false | **`true` from the first release** (§4.4) |
| `plugins.updater.allowDowngrades` | Default false | Leave off |
| `plugins.updater.dangerous*` | Default false | Never |

- Capability: `updater:default`. Relaunch from JS also needs the process plugin [S].
- Endpoint variables: `{{current_version}}`, `{{target}}`, `{{arch}}` [S].

### 4.2 Keys

- Generate: `tauri signer generate -w <path>`. Signing cannot be disabled [S].
- Build env: `TAURI_SIGNING_PRIVATE_KEY` (content or path) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. **`.env` files do not work** [S].
- Losing the private key means installed copies can never update again [S]. Keep an offline backup.
- This is separate from Authenticode. Unsigned installers still trigger SmartScreen [M].

### 4.3 `latest.json`

Required: `version`, `platforms.<key>.url`, `platforms.<key>.signature` (the `.sig` **content**). Optional: `notes`, `pub_date` (RFC 3339) [S].

- Windows key: `windows-x86_64`. The plugin first looks for `windows-x86_64-nsis` or `-msi`, matching how the app was installed [S].
- The whole file is validated before the version check, so one incomplete platform breaks updates for everyone [S].

### 4.4 Windows behaviour

- `install()` **exits the process** with `std::process::exit(0)` [S]. Save or prompt for unsaved documents **before** calling it; `on_before_exit` is the last hook and cannot cancel.
- The NSIS installer runs with `/P /UPDATE /R /ARGS …` and relaunches the app with its **original arguments**, so a file opened by double-click reopens [S]. `basicUi` does not pass `/R`. Disable with `restart_after_install(false)`.
- `quiet` cannot elevate, so it works only for per-user installs or an already elevated app [S].
- **Downgrade gap:** the signature covers the installer, not the `version` in `latest.json`. Someone able to alter the JSON could offer an old signed build as new. `requireSignedVersion` closes this, but rejects releases signed by a Tauri CLI older than 2.12 [S].
- UX [D]: check at most daily, notify quietly, download in the background, and install only on a click. Include an off switch. Send nothing beyond the request itself.

### 4.5 tauri-action

Use **`tauri-apps/tauri-action@v1`**. Many online examples still use `@v0`, whose input names differ [S, compared `action.yml` files]:

| v0 | v1 |
|---|---|
| `includeUpdaterJson` | `uploadUpdaterJson` (default true) |
| `assetNamePattern` | `releaseAssetNamePattern` |
| `includeDebug`, `includeRelease`, `appName`, `appVersion`, `bundleIdentifier`, `iconPath`, `distPath`, `isGitea` | Not inputs in v1 |
| — | New: `uploadUpdaterSignatures` (default true), `uploadWorkflowArtifacts`, `mobile` |

- Needs `permissions: contents: write`, `GITHUB_TOKEN`, and both signing secrets in `env` [S].
- `tagName: v__VERSION__`; the action fills in the version [S].
- `updaterJsonPreferNsis` defaults to **false**, so the plain `windows-x86_64` key points to the MSI if both are built [S]. Build only NSIS (`bundle.targets: ["nsis"]`) and the problem disappears. That also avoids the VBSCRIPT requirement for MSI.
- No `.sig` files means `latest.json` is skipped with only a warning [S]. Fail CI if it is missing.
- `releaseDraft: true` is a good safety gate, but `/releases/latest/` ignores drafts and prereleases until published [M].
- Private repos do not work with this endpoint without an auth header [M].

### 4.6 Installer

| Setting | Values and default | Ours |
|---|---|---|
| `bundle.windows.nsis.installMode` | `currentUser` (default, HKCU, no admin) / `perMachine` (HKLM, admin) / `both` (always needs admin) [S] | `currentUser` |
| `bundle.windows.webviewInstallMode` | `downloadBootstrapper` (default, +0 MB) / `embedBootstrapper` (+1.8) / `offlineInstaller` (+127) / `fixedRuntime` (+180) / `skip` [S] | Default. Windows 10 (April 2018 or later) and 11 include WebView2 |
| `bundle.windows.nsis.installerHooks` | Path to `.nsh` with `NSIS_HOOK_PRE/POSTINSTALL`, `…UNINSTALL` [S] | Used in §5.1 |

The updater's `installMode` and the NSIS `installMode` are unrelated settings with the same name.

---

## 5. Windows integration

### 5.1 File association

```json
"fileAssociations": [{ "ext": ["pdf"], "name": "SongPDFViewer.pdf",
  "description": "PDF Document", "mimeType": "application/pdf", "role": "Editor" }]
```

- **Always set `name`.** It becomes the Windows ProgID; if omitted, the ProgID is just `pdf` [S].
- Tauri's NSIS macro writes `Software\Classes\.pdf` and the ProgID's `shell\open\command` as `"app.exe" "%1"` [S]. It does **not** write `OpenWithProgids`, `Capabilities` or `RegisteredApplications`.
- Reinstall trap: the macro backs up the current `.pdf` value each time. From the second install that is our own ProgID, so uninstall restores a dead entry [S, from reading the macro]. Fix it in `POSTUNINSTALL`.
- An app cannot silently make itself the default on Windows 8 or later; the user has to choose [M].

Add through `NSIS_HOOK_POSTINSTALL`, and remove in `POSTUNINSTALL`:

1. `Software\Classes\.pdf\OpenWithProgids` with value `SongPDFViewer.pdf`
2. `Software\SongPDFViewer\Capabilities` with `ApplicationName`, `ApplicationDescription` and `FileAssociations\.pdf`
3. `Software\RegisteredApplications` with value `Song PDF Viewer` pointing to that path
4. `!insertmacro UPDATEFILEASSOC` to refresh Explorer icons

A "Make default" button then opens `ms-settings:defaultapps?registeredAppUser=Song%20PDF%20Viewer`. Use `registeredAppMachine` for per-machine installs. The parameter needs Windows 11 with the April 2023 update or later; use plain `ms-settings:defaultapps` elsewhere [S].

### 5.2 Opening files

- **First launch:** read `std::env::args_os()` in `setup`. Store the paths in managed state and let the frontend **pull** them with a command when ready; an event emitted at startup can fire before the UI is listening.
- **Already running:** `tauri-plugin-single-instance` calls back with `(app, args, cwd)`. Register it **first** [S]. `args[0]` is the exe. Resolve relative paths against `cwd`, not our own.
- The callback must unminimise, show and focus the window itself; by default nothing happens [S].
- Keep the callback short. The second process waits up to 10 s for it to return [S].
- Use plugin 2.5.4 or later: earlier versions split arguments containing `|` [S]. 2.5.5 fixes a startup race.
- Arguments are converted lossily to UTF-8 when forwarded [S], so unpaired surrogates in file names break. Rare.
- **Trap in Tauri's official [file-associations example](https://github.com/tauri-apps/tauri/blob/dev/examples/file-associations/src-tauri/src/main.rs):** it tries `Url::parse` first. `C:\a\x.pdf` parses as a URL with scheme `c`, `to_file_path` then fails, and the file is **silently dropped**. Confirmed by running the `url` crate on Linux. Treat an argument as a URL only if it starts with `file://`.
- Selecting several files in Explorer starts one process per file [M], so expect a burst of callbacks and open them as tabs.
- macOS later: files arrive through `RunEvent::Opened { urls }`, not arguments [S]. Put both behind one `open_paths()` function.

### 5.3 Other integration

| Feature | Verdict | Note |
|---|---|---|
| Recent files in the jump list | KEEP | `SHAddToRecentDocs`; needs the ProgID registered [M] |
| "Print" verb in Explorer | KEEP | `shell\print\command` = `"app.exe" --print "%1"`, through the NSIS hook [M] |
| Drag and drop to open | KEEP | Tauri window drag-drop event gives real paths [M] |
| Preview handler / thumbnails | SKIP for v1 | Needs a separate COM DLL loaded into a system host process [M] |
| Virtual PDF printer | SKIP | Windows ships one |
| Background updater service | SKIP | The bloat we are avoiding |

---

## Sources

**Adobe (search summaries only)**
[Page size](https://helpx.adobe.com/acrobat/desktop/print-documents/set-up-and-print-pdfs/page-size.html) ·
[Mixed sizes](https://helpx.adobe.com/acrobat/kb/print-mixed-page-sizes-acrobat.html) ·
[Multiple pages](https://helpx.adobe.com/acrobat/kb/print-multiple-pages-per-sheet.html) ·
[Posters](https://helpx.adobe.com/acrobat/desktop/print-documents/booklets-posters-banners/posters-banners.html) ·
[Large documents](https://helpx.adobe.com/acrobat/desktop/print-documents/set-up-and-print-pdfs/large-documents.html) ·
[Booklets](https://helpx.adobe.com/acrobat/kb/print-booklets-acrobat-reader.html) ·
[Print comments](https://helpx.adobe.com/acrobat/desktop/print-documents/use-secure-and-special-print-mode/print-comments.html) ·
[Print forms](https://helpx.adobe.com/acrobat/desktop/work-with-pdf-forms/share-forms/print-forms.html) ·
[Basic printing](https://helpx.adobe.com/acrobat/using/basic-pdf-printing-tasks.html) ·
[Manual duplex](https://helpx.adobe.com/acrobat/desktop/print-documents/print-duplex-and-multi-page-document/manual-print-face-down.html) ·
[Double-sided](https://helpx.adobe.com/ph_fil/acrobat/kb/print-double-sided-acrobat-reader.html) ·
[Advanced settings](https://helpx.adobe.com/acrobat/using/advanced-pdf-print-settings.html) ·
[Printer marks](https://helpx.adobe.com/acrobat/using/printer-marks-hairlines-acrobat-pro.html) ·
[Acrobat XI marks](https://www.manualsdir.com/manuals/753828/adobe-acrobat-xi.html?page=434)

**Microsoft (read from the MicrosoftDocs GitHub repos)**
[EnumPrinters](https://learn.microsoft.com/en-us/windows/win32/printdocs/enumprinters) ·
[DocumentProperties](https://learn.microsoft.com/en-us/windows/win32/printdocs/documentproperties) ·
[DeviceCapabilities](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-devicecapabilitiesw) ·
[DEVMODE](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-devmodew) ·
[GetDeviceCaps](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-getdevicecaps) ·
[StretchDIBits](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-stretchdibits) ·
[StartPage](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-startpage) ·
[ResetDC](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-resetdcw) ·
[AbortDoc](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-abortdoc) ·
[Default Apps settings](https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-default-apps-settings)

**Tauri (read from GitHub)**
[Updater](https://v2.tauri.app/plugin/updater/) ·
[Updater config source](https://github.com/tauri-apps/plugins-workspace/blob/v2/plugins/updater/src/config.rs) ·
[Single instance](https://v2.tauri.app/plugin/single-instance/) ·
[Windows installer](https://v2.tauri.app/distribute/windows-installer/) ·
[tauri-action](https://github.com/tauri-apps/tauri-action) ·
[NSIS template](https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi)
