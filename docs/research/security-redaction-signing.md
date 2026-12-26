# Security, redaction and signing: Acrobat feature research

Researched 2026-12-26 for Song PDF Viewer.

**Evidence labels**
- **[Sn]**: supported by the search-result summary of that source (list at the end). Adobe hosts were unreachable from the research session, so **no source page was opened directly**; treat exact UI wording as "very likely", not quoted.
- **[M]**: from memory (Acrobat UI, ISO 32000-1/-2, ETSI EN 319 142-1, RFCs). Not checked against a source. Every implementation note is [M] unless tagged.
- **[D]**: our design recommendation, not an Acrobat fact.
- **VERIFY**: check against the spec or a live Acrobat before relying on it.

Verdicts: **KEEP** / **LATER** (useful, not v1) / **SKIP** (bloat, AI, cloud or telemetry, or obsolete).

---

## 1. Password security (standard security handler)

| Feature | Acrobat options and defaults | Verdict | Implementation note |
|---|---|---|---|
| Open password | "Require a password to open the document"; off by default [M] | KEEP | User password. Empty user password = anyone can open. |
| Permissions password | "Restrict editing and printing"; off by default [M] | KEEP | Owner password. Must differ from the open password. With only this set, the file is encrypted but opens for anyone, and compliance with `/P` is voluntary for the viewer [S1]. Say so in the UI. |
| Printing Allowed | None / Low Resolution (150 dpi) / High Resolution [S2, dpi M] | KEEP | Bits in 1.1. For "low", our print path must rasterise at ≤150 dpi. |
| Changes Allowed | None / Inserting, deleting, and rotating pages / Filling in form fields and signing existing signature fields / Commenting, filling in form fields, and signing existing signature fields / Any except extracting pages [M; last value S3] | KEEP | Levels are **not cumulative**: commenting does not grant page assembly. |
| Copying | "Enable copying of text, images, and other content"; off when restrictions are enabled [M] | KEEP | Bit 5. When on, also set bit 10. |
| Screen reader access | "Enable text access for screen reader devices for the visually impaired"; on [M] | KEEP | Bit 10. PDF 2.0 deprecates the restriction: always write 1, never block assistive tech. |
| Compatibility | Acrobat 6+: 128-bit RC4. Acrobat 7+: 128-bit AES. Acrobat X+: 256-bit AES [S4]. A third-party guide says the default is 128-bit [S5]. VERIFY in current builds | KEEP, but write only AES | Default to AES-256 **R6** [D]. Offer AES-128 as "older readers". Read RC4-40/128 and R5; never write them. |
| What to encrypt | All contents / All except metadata / Only file attachments [S6, documented for certificate security; same choices for passwords M] | KEEP | See 1.2. Default: all contents. |
| Strength meter | Shown for the open password [M] | KEEP | Local only. |
| Security policies | Save settings as a reusable policy [S7] | LATER | Local presets; never store the password by default. |
| Remove security | "No Security"; needs the owner password [M] | KEEP | Requires a full rewrite. |
| Adobe Experience Manager / server policies | Server-side rights management [M] | SKIP | Cloud. Detect a non-`Standard`/`Adobe.PubSec` `/Filter` and show a clear "unsupported protection" message. |

### 1.1 `/P` bits (1-based; signed 32-bit; 1 = allowed) [mapping S1, values M]

| Bit | Value | Meaning (R≥3) |
|---|---|---|
| 3 | 4 | Print (low quality only, if bit 12 is clear) |
| 4 | 8 | Modify contents, other than what bits 6, 9, 11 control |
| 5 | 16 | Copy / extract |
| 6 | 32 | Add/modify annotations and fill forms; with bit 4, also create/modify fields |
| 9 | 256 | Fill existing fields (incl. signature fields) even if bit 6 is clear |
| 10 | 512 | Accessibility extraction (always 1 in PDF 2.0) |
| 11 | 1024 | Assemble: insert, delete, rotate pages, bookmarks, thumbnails; even if bit 4 is clear |
| 12 | 2048 | High-quality print (needs bit 3) |

Reserved: bits 1-2 = 0; 7-8 and 13-32 = 1. Base "nothing allowed" = `0xFFFFF0C0` = **-3904**; everything allowed = **-4**. Add:

| Dropdown value | Add to -3904 |
|---|---|
| Print none / low / high | 0 / 4 / 2052 |
| Changes none | 0 |
| Insert, delete, rotate | 1024 |
| Fill and sign | 256 |
| Comment, fill, sign | 288 (32+256) |
| Any except extracting | 1320 (8+32+256+1024) |
| Copy / screen reader | 16 / 512 |

No bit means "extract pages"; our page-extract command should require bit 5 or owner access [D]. In R2 files bits 9-12 are undefined: derive those rights from bits 3, 4, 5, 6.

### 1.2 Handler matrix

| Target | V / R | Crypt filter | Notes |
|---|---|---|---|
| RC4-40 | 1 / 2 | none | read only |
| RC4-128 | 2 / 3 (4 / 4 if metadata is excluded) | none or `V2` | read only |
| AES-128 | 4 / 4 | `AESV2` | PDF 1.6; MD5-based KDF |
| AES-256, Acrobat 9 | 5 / 5 | `AESV3` | read only; weak password check, deprecated |
| AES-256, Acrobat X+ / PDF 2.0 | 5 / 6 | `AESV3` | write default |

- R6 password: SASLprep, UTF-8, truncate to 127 bytes; iterated hash = Algorithm 2.B. Older revisions: PDFDocEncoding, 32 bytes.
- `/Perms`: 16 bytes, AES-256-ECB with the file key; bytes 0-3 = P little-endian, 9-11 = `adb` [S1]; 4-7 = FF, byte 8 = `T`/`F` for EncryptMetadata. On mismatch with `/P`, warn and use the stricter set [D].
- Except metadata: `EncryptMetadata false`, and the XMP stream uses the `Identity` crypt filter. For R4 this flag also alters key derivation.
- Attachments only: `StmF` and `StrF` = `Identity`, `EFF` = `StdCF`, `AuthEvent /EFOpen`. Filenames and the visible document stay readable: tell the user.
- Never encrypt: the `/Encrypt` dictionary's strings, trailer `/ID`, xref streams, signature `/Contents`. Strings inside object streams are not encrypted separately.
- Fresh random IV per string/stream. On R6, never reuse old file keys when the password changes.
- **PDFex**: encryption has no integrity protection, and partially encrypted files let an attacker add plaintext objects that exfiltrate decrypted content; all 27 tested viewers were vulnerable to at least one variant [S8]. So: warn on mixed encrypted/plaintext files and block every automatic network action in them [D].

---

## 2. Certificate security (public-key handler)

| Feature | Acrobat options and defaults | Verdict | Implementation note |
|---|---|---|---|
| Encrypt to recipients | Recipient list from trusted identities, file or directory search; per-recipient permissions [M] | LATER (opening: KEEP) | `/Filter /Adobe.PubSec`, `/SubFilter /adbe.pkcs7.s5` with V4/V5; read `s3`/`s4`. One CMS EnvelopedData per permission group in the crypt filter's `Recipients`. |
| Algorithm | 128-bit AES (Acrobat 7+) or 256-bit AES (Acrobat 9+) [S6] | LATER | Write AES-256 only. |
| What to encrypt | All / all except metadata / attachments only [S6] | LATER | As 1.2. |
| Permissions | Same print/changes/copy levels, per recipient [M] | LATER | Each envelope holds a 20-byte seed + 4 permission bytes. Key = hash(seed ‖ all recipient DER blobs in order ‖ `FFFFFFFF` if metadata is plaintext), SHA-1 for V4, SHA-256 for V5. Permission byte order: VERIFY against another implementation. Always include the author's own certificate or they lock themselves out. |
| LDAP directory search | Configurable servers [M] | SKIP | Enterprise bloat. |

---

## 3. Redaction and sanitising

### 3.1 Options

| Feature | Acrobat options and defaults | Verdict | Implementation note |
|---|---|---|---|
| Mark | Text/image selection, area, whole page(s) [M] | KEEP | `/Subtype /Redact` annotation: `QuadPoints`, `Rect`, `IC` (fill), `OverlayText`, `DA`, `Q`, `Repeat`, `RO`. **Marks remove nothing.** Show an "N unapplied redactions" banner, and warn on save, print and export [D]. |
| Appearance | Redacted area fill (default black), outline colour, mark opacity [M] | KEEP | `RO` (form XObject) takes precedence over `IC`/`OverlayText`. |
| Overlay text | "Use Overlay Text" (off): custom text with font, size, auto-size, colour, alignment, **Repeat** to fill the area [S9, details M] | KEEP | Overlay is real text after applying: use a known font. |
| Redaction codes | Code sets, one or more codes per mark [S9]; built-in US FOIA and US Privacy Act sets [M] | KEEP | Ship as editable local JSON; import/export. |
| Repeat Mark Across Pages | Right-click a mark; same position on several pages [S9]. All / odd / even / range [M] | KEEP | Copies geometry, not content matching. Normalise for page rotation and differing CropBox. |
| Search and redact | Single word or phrase / multiple words / patterns; current document or folder [M]. Whole word, case-sensitive [M] | KEEP | Always mark-then-review; never auto-apply. |
| Patterns | Phone numbers, credit cards, email, Social Security numbers, dates; locale selectable [S10]. Regexes live in `SearchRedactPatterns.xml` [S10] | KEEP | Rust `regex` (linear time). Add Luhn check, custom regex, IBAN and IP address [D]. Search must join runs across lines, hyphens and ligatures. |
| Partial word | Mark whole words or N characters from start/end [M] | KEEP | e.g. all but the last 4 digits. |
| Search blind spots | Not surfaced by Acrobat as far as I recall [M] | KEEP [D] | Report pages with no text layer, and fonts with no Unicode mapping: search cannot see those. Also search annotations, form values, bookmarks, metadata and attachment names. |
| Apply | Irreversible after save; offers to also remove hidden information [M]. Not permanent until saved [S9] | KEEP | Force Save As with suffix `_Redacted`, full rewrite. |
| AI-suggested redaction | [M] | SKIP | AI/cloud. |

### 3.2 What "Remove Hidden Information" / "Sanitize" covers

Categories [S11]: metadata; file attachments; bookmarks; embedded search index; comments and markups; form fields; hidden text; hidden layers; deleted or cropped content; links, actions and JavaScript; overlapping objects. Removing any of these also drops digital signatures and Reader extensions [S11]. Remove Hidden Information lets you choose; Sanitize does everything at once [S11]. One user reports Sanitize left cropped content that Remove Hidden Information then caught [S12].

| Category | We must remove [D/M] |
|---|---|
| Metadata | `/Info`; **every** `/Metadata` stream (catalog, page, image, font); `/PieceInfo`; `LastModified`; `/Thumb`; regenerate `/ID`; image EXIF/XMP |
| Attachments | `/Names/EmbeddedFiles`, FileAttachment annotations, `/AF`, portfolio `/Collection`, rich media / 3D |
| Index | Embedded search index in `/PieceInfo` |
| Comments | Annotations, popups, `/RC`, `/Contents`, reply threads |
| Form fields | Flatten or remove; `/V`, `/DV`, `/Opt`, `/XFA` |
| Hidden text | Render mode 3/7, same colour as background, fully covered, off-page. The OCR layer is render mode 3: make it a **separate choice**, or scans lose searchability |
| Hidden layers | OCGs off in the default config: delete their content, flatten the rest, drop `/OCProperties` |
| Cropped/deleted | Content outside CropBox, cropped image pixels, earlier revisions, unreferenced objects |
| Actions | `/OpenAction`, all `/AA`, `/A`, `/Next` chains, `/Names/JavaScript`, `/URLS`, web-capture data |
| Overlapping objects | Fully occluded vectors, images, text |
| Often missed | `/ActualText`, `/Alt`, `/E`, structure tree, article threads, named destinations, page labels, bookmark titles, optional-content names, font subset leftovers |

### 3.3 True removal: rules for "Apply"

1. **Text.** Rewrite content streams: delete each glyph whose box intersects the region, split `Tj`/`TJ`. Handle Type 3 glyph procedures, `ActualText` on marked content, and invisible OCR text.
2. **Glyph-position leak.** Even with text deleted, remaining positioning data lets attackers recover names; of 11 tools tested (Acrobat included), 2 left the text and the rest kept positioning information [S13]. So do not preserve the deleted run's original kerning/advances: collapse to one absolute offset, rounded to a coarse grid, and optionally expand the box to a uniform width. Box width itself still leaks approximate length.
3. **Images.** Decode, overwrite pixels with a constant, re-encode; also overwrite `SMask`, `Mask`, `Alternates` and OPI proxies. Never re-embed the original JPEG with a cover. JPEG: work on decoded pixels, extending to MCU boundaries. If the codec cannot be re-encoded (JBIG2, JPX), transcode to Flate. Inline images (`BI…EI`) too. If any image cannot be decoded, **fail closed** by removing the whole image.
4. **Shared objects.** Form XObjects, images and patterns can be used many times: clone, redact the clone in that placement's matrix, repoint. Check whether the original is still referenced elsewhere; if so tell the user the content survives there. Recurse into nested forms, tiling patterns, soft-mask groups and annotation appearances.
5. **Vectors.** Text converted to outlines is paths: remove intersecting paths or clip geometrically. A clip operator alone hides but does not remove.
6. **Derived copies.** Purge the same content from structure tree, bookmarks, form values, annotations under the region, thumbnails, metadata, attachments.
7. **Fonts.** Re-subset if practical: a subset containing only redacted characters leaks them; also `ToUnicode`, `CharSet`.
8. **File level.** Full rewrite with garbage collection, **never incremental**: an incremental save keeps the original bytes. Clear our autosave, undo and render caches.
9. **Verify** [D]: reopen output, extract text and rasterise the region, scan decompressed streams for the removed strings; report pass/fail.

### 3.4 Blur and pixelate

| Mode | Secure? | Rule |
|---|---|---|
| Overlay or annotation with blur look | No | Original remains. Offer only if labelled cosmetic. |
| Blur/mosaic baked into pixels | **Still no for text** | Tools reconstruct pixelated text by guessing characters and comparing the re-pixelated result; Bishop Fox advises solid bars over pixelation, blur or swirl [S14]. |
| Blur-look redaction | Yes | Destroy the source first (3.3), then draw a pattern generated from **random or constant data**, not from the source pixels. |

Provide "Blur" and "Pixelate" as (a) *visual effect*, baked in with underlying objects removed and labelled "not for secrets", and (b) the *redaction style* in the last row [D].

---

## 4. Digital signatures

### 4.1 Digital IDs and signing options

| Feature | Acrobat options and defaults | Verdict | Implementation note |
|---|---|---|---|
| PFX / P12 file | Import or create; password and timeout [S15] | KEEP | Support legacy (3DES/RC2) and modern PBES2 PFX. Zeroise keys. |
| Windows Certificate Store | Offered for new self-signed IDs [S15]; store certificates are listed automatically [M] | KEEP | Use CNG key handles (`CryptAcquireCertificatePrivateKey`, `NCryptSignHash`); most keys are non-exportable. Smart cards/tokens work through this route. Put behind a `KeyProvider` trait for other OSes. |
| New self-signed ID | 2048-bit RSA option; expires after five years [S15]. Fields: name, unit, organisation, email, country, usage [M] | KEEP | Default RSA-3072 or P-256 [D]. Recipients see "unknown" until they trust it. |
| PKCS#11 | Module loading [M] | LATER | Loads third-party DLLs: opt-in. |
| Cloud / roaming ID | CSC API providers, Acrobat Sign [M] | SKIP | Cloud. |
| Appearance | Named presets. Graphic: none / imported / name. Text toggles: name, date, location, reason, distinguished name, logo, labels, Acrobat version. Text direction, digits [M] | KEEP | Widget `/AP /N`; do not reproduce Adobe's logo. Appearance proves nothing: never draw a tick inside it. |
| Reason / location / contact | Shown at signing only if enabled in preferences [S16] | KEEP | `/Reason`, `/Location`, `/ContactInfo`. |
| Visible / invisible | Certify: both [S17]. Approval: normally visible [M] | KEEP | Invisible: zero-size `Rect` widget, still attached to a page. |
| Format | PKCS#7 detached (default) or CAdES-equivalent [S16] | KEEP | Default to CAdES [D]. See 4.2. |
| Hash | SHA-256 default [M] | KEEP | SHA-256/384/512; never write SHA-1. |
| Include revocation status | Signing preference [S18]; on by default [M, VERIFY] | KEEP | PKCS#7: signed attribute `1.2.840.113583.1.1.8`. Not in CAdES: use DSS. |
| Certify | One certification, and it must be the first signature [S17]. Levels in 4.3 | KEEP | |
| Lock document after signing | Checkbox [S17] | KEEP | Signature field `/Lock` with `/P 1` plus a FieldMDP reference. |
| Timestamp server | Off until configured; URL and optional login [M] | KEEP | User-entered RFC 3161 URL; disclose that a hash is sent. |
| View document while signing (preview mode) | Preference [M] | LATER | Equivalent: warn before signing about dynamic content (4.5). |
| Clear signature | Signer only, for own signature [M] | KEEP | Restore the revision before signing or append an update; warn if later signatures exist. |

### 4.2 `/SubFilter` values

| Value | Use |
|---|---|
| `adbe.pkcs7.detached` | Acrobat default; read and write |
| `ETSI.CAdES.detached` | PAdES baseline, required there [S19]; read and write |
| `ETSI.RFC3161` | Document timestamp, `/Type /DocTimeStamp`; read and write |
| `adbe.pkcs7.sha1`, `adbe.x509.rsa_sha1` | Deprecated; read only, show "legacy algorithm" |

| PAdES level | Adds |
|---|---|
| B-B | CMS with `content-type`, `message-digest`, `signing-certificate-v2`. **No `signing-time` attribute**: claimed time goes in `/M` only. No `/Cert` key. |
| B-T | Timestamp token as unsigned attribute `1.2.840.113549.1.9.16.2.14`, over the SignerInfo **signature value** (not the document) |
| B-LT | Catalog `/DSS` with `Certs`, `OCSPs`, `CRLs` for signer and TSA chains [S19]. `VRI` is discouraged per one secondary source [S19]: read it, do not write it |
| B-LTA | Document timestamp over file + DSS; renew before the TSA certificate or algorithm weakens |

"LTV enabled" in Acrobat = every chain has embedded revocation data and it validates offline [M]. DSS and timestamps are appended **incrementally**, and are allowed after signing even at DocMDP level 1 in PDF 2.0.

### 4.3 Certification levels (`/DocMDP`, `/TransformParams /P`)

| Acrobat label [S17] | P | Allowed later |
|---|---|---|
| No changes allowed | 1 | Nothing except DSS / document timestamp |
| Form fill-in and digital signatures | 2 (default if `P` missing) | Fill fields, instantiate page templates, sign |
| Annotations, form fill-in, and digital signatures | 3 | Above, plus create/modify/delete annotations |

Store: signature `/Reference` → `TransformMethod /DocMDP`, params `/V /1.2`, and catalog `/Perms /DocMDP` → the signature. Default to P=2; P=1 is safest.

### 4.4 Writing a signature: ByteRange and incremental rules

1. Serialise with fixed-width placeholders: `/ByteRange [0 ********** …]` and `/Contents <000…>` (reserve 16 KiB, 32 KiB with timestamp). Patch in place without changing length. If the CMS does not fit, retry with a larger reservation; never truncate.
2. The gap is exactly the hex string **including** `<` and `>`. Range 2 runs to end of file.
3. Keep the signature dictionary out of object streams so offsets are stable. `/Contents` is never encrypted; encrypt **before** signing, and never change encryption afterwards.
4. AcroForm `/SigFlags 3`. If any signature exists, the save path must be **append-only**: no garbage collection, linearise, optimise or object renumbering. Copy original bytes verbatim and append.
5. Match the previous xref style (table or stream), set `/Prev`, keep `/ID[0]`. A missing newline after the prior `%%EOF` belongs to the appended part.
6. Each signature covers all earlier revisions. Second and later signatures are new increments.
7. Do not set `/NeedAppearances true` after signing or regenerate appearances on open: that creates a modification.
8. Build, hash and sign one buffer, write to a temp file, re-validate, then atomically rename.

### 4.5 Validation

**Overall states** (never use only colour):

| State | Acrobat look | When |
|---|---|---|
| Valid | Green tick [S20]; blue ribbon for certified [S17] | Integrity OK, chain trusted, only permitted changes |
| Unknown | Magnifying glass in the Acrobat 9 guide [S20]; yellow warning triangle in current builds [M] | Signer untrusted, or revocation/chain check incomplete |
| Invalid | Red X: authenticity or integrity check failed [S20] | Digest/signature mismatch, disallowed change, revoked |
| Modified since signing | Rolled up into document status; unsigned changes after the last approval signature flag a problem [S20] | Signature valid for its revision, changes after it |

Report **separate facts** rather than one tick [D]: bytes intact / changes since / identity trusted / certificate valid at time T / time source / LTV.

| Check | Rule |
|---|---|
| ByteRange | Exactly 4 non-negative integers; starts at 0; no overlap or overflow; gap equals this field's own `/Contents` token at its parsed offset; range end coincides with a revision's end. Else **invalid**. |
| Missing pieces | Missing/empty/`null` `Contents` or `ByteRange` is **invalid**, never "unknown" or silently skipped (signature-forgery class; Acrobat Reader DC was affected [S21]). |
| CMS | Digest equals `message-digest`; signature over DER-re-encoded signed attributes; `signing-certificate-v2` matches; exactly one SignerInfo; reject trailing non-zero data. |
| Chain | Build to a trust anchor; validity dates, basicConstraints, keyUsage (digitalSignature/nonRepudiation), EKU policy, name constraints. |
| Revocation | OCSP then CRL; embedded data first. Acrobat: "Require certificate revocation checking" governs approval signatures; always checked for certifying signatures [S18]. |
| Time | Acrobat verifies using: creation time (default) / secure timestamp time / current time [S18]; expired timestamps are accepted by default [S18]. Signer-claimed time is untrusted: label it "signer's clock". |
| Verify on open | Preference [S18], on by default [M]. |
| Trust anchors | Acrobat uses AATL and EUTL, and does **not** trust Windows roots unless enabled [M]. We: Windows root store plus user-added; EUTL opt-in download; do not bundle AATL without checking its licence. Results can therefore differ from Acrobat: name the trust source in the UI. |

**Signatures panel**: per signature: status, signer, reason, location, time source, permitted changes, certificate viewer, field and page, "Click to view this version" (bytes `0..range end`), compare with current, validate all, add verification information [M]. KEEP all but Adobe's "compare" extras.

### 4.6 Detecting changes after signing

Cryptography only proves the signed revision. If the file is longer than the signed range, compare revisions structurally:

1. Parse signed revision **R** solely from its own bytes, and the final document **F** independently. Resolve signed values from R, never from F.
2. Diff the **reachable object graph** from the catalog, not raw object numbers. Handle hybrid xrefs, object streams, and freed or reused objects.
3. **Allowlist, default deny**, by the strictest level in force (earliest DocMDP, plus every FieldMDP/Lock):

| Change | No DocMDP | P1 | P2 | P3 |
|---|---|---|---|---|
| DSS, document timestamp | ok | ok | ok | ok |
| Unlocked field `/V` + matching `/AP` | ok | no | ok | ok |
| New signature in an existing field | ok | no | ok | ok |
| New signature field | report | no | report | report |
| Annotations | report | no | no | report |
| Page content, resources, page tree, MediaBox, **fonts**, OCG state, scripts/actions, catalog other | flag as modified | no | no | no |

| Attack | Mechanism | Counter |
|---|---|---|
| Incremental saving [S21] | Content appended after the range | Steps 1-3 |
| Signature wrapping [S21] | Moves signed bytes, alters ByteRange and xref | Strict ByteRange check |
| Universal forgery [S21] | Malformed/missing Contents or ByteRange | Fail closed |
| Shadow: Hide / Replace / Hide-and-Replace [S22] | Attacker plants hidden content **before** signing, reveals it later with a standards-compliant update. 16 of 29 viewers vulnerable | Never call xref-only, font, overlay or form-appearance changes harmless. Before signing, scan for unreferenced/duplicate objects, covered content, hidden OCGs, `/V` ≠ `/AP`; offer cleanup |
| Evil Annotation (P3) [S23] | Permitted annotation covers certified text | List every post-certification annotation in the panel; warn on FreeText, Stamp, Redact |
| Sneaky Signature (P2) [S23] | New signature field appearance overlays content | Treat fields added after certification as suspicious; flag overlap with content; an invalid added signature degrades document status |

Build a regression corpus from the published pdf-insecurity.org samples.

### 4.7 Not a digital signature

| Feature | Verdict | Note |
|---|---|---|
| Fill & Sign (typed/drawn/image mark) | KEEP | Label it "ink signature: no cryptographic protection". |
| Request e-signatures, Acrobat Sign, send for signature | SKIP | Cloud. |
| Reader usage rights (`/UR3`) | SKIP | Adobe-proprietary; preserve on append. |

---

## 5. Protected View and safe handling

| Feature | Acrobat options and defaults | Verdict | Implementation note |
|---|---|---|---|
| Protected Mode (sandbox) | Required for Protected View [S24]; on by default in Reader [M] | KEEP (as design) | Parse/render in a separate low-privilege process: AppContainer or restricted token, job object, no network, file handles passed in. The parser is the main risk; the WebView never sees raw PDF bytes. |
| Protected View | Off (default) / Files from potentially unsafe locations (recommended) / All files; privileged locations exempt [S24] | KEEP, better default | Default to "unsafe locations" [D]: read `Zone.Identifier` ADS, ZoneId ≥ 3. Show a bar with "Enable editing". Read-only: no scripts, links, attachments, saves or printing until enabled. Propagate the zone mark to extracted attachments. |
| Enhanced Security | On; privileged files, folders, hosts [M] | KEEP (trusted folders only) | No cross-domain policy files. |
| JavaScript | "Enable Acrobat JavaScript" on; menu-execution and global-object options [M] | KEEP, **off** | No general engine in v1. Natively recognise the standard form calls (`AFNumber_Format`, `AFDate_FormatEx`, `AFSimple_Calculate`, …), which covers most real forms with no scripts running. Any later engine: no file, network, `app.launchURL`, or `submitForm`; time and memory limits. |
| Launch actions | Warning; executable types blocked [M] | SKIP | Never execute. Show the target as text. A `Launch` to a PDF may open after a prompt. |
| Web links | Trust Manager: block all / allow all / per-site list; asks for unlisted sites [M] | KEEP | Show the full URL with punycode; allow only `http`, `https`, `mailto`. Block `file:`, `javascript:` and custom schemes. Never fetch automatically. |
| UNC paths | n/a | KEEP (block) [D] | `\\host\share` in `GoToR`, `Launch`, `F` filespecs, images or URI leaks NTLM credentials. Reject before touching the filesystem. |
| Attachments | `.exe`, `.bat`, `.bin` cannot be opened; allow and block lists; prompt for unlisted types [S25] | KEEP | Never open directly; Save As only, sanitised filename (no paths, bidi overrides or trailing dots), add the zone mark. Embedded PDFs open in Protected View. Decompression-size cap. |
| Other automatic actions | `SubmitForm`, `ImportData`, `GoToR`, `GoToE`, `Rendition`, `RichMediaExecute` [M] | KEEP (prompt or block) | Block on open/`AA` triggers; on user click, show destination and field data. Follow `/Next` chains with a cycle limit. |
| Multimedia, 3D, Flash | Per-type trust [M] | SKIP | Show the poster image. |
| External streams / XObjects | Off by default [M] | SKIP | Never load (`/F` in stream dictionaries, reference XObjects). |
| XFA | Acrobat renders [M] | LATER | Static XFA: use the AcroForm fallback. Dynamic: show a notice. Disable XML external entities and expansion. |
| Telemetry, cloud reputation | [M] | SKIP | |

Parser limits [D]: recursion depth, object count, stream expansion ratio, image dimensions, xref `/Prev` loops.

---

## 6. Accessibility check and preflight (brief)

| Feature | Acrobat | Verdict | Note |
|---|---|---|---|
| Full Check | Checks against standards such as PDF/UA and WCAG [S26]. Results: passed, failed, needs manual check, skipped [S26, "passed" M] | LATER | |
| Document rules [M] | Accessibility permission flag, image-only PDF, tagged PDF, logical reading order (manual), primary language, title, bookmarks, colour contrast (manual) | LATER | Cheap subset for v1: the first three plus language and title. `/ViewerPreferences/DisplayDocTitle` must be true. |
| Page content rules [M] | Tagged content, tagged annotations, tab order, character encoding, tagged multimedia, screen flicker, scripts, timed responses, navigation links | LATER | Tab order = page `/Tabs /S`. |
| Forms, alt text, tables, lists, headings [M] | Tagged fields, field descriptions (`/TU`); alternate text present, not nested, associated; rows, TH/TD, headers, regularity, summary; Lbl/LBody; nesting | LATER | Structure-tree walk. |
| Auto-tagging | [M] | SKIP | AI/cloud. |
| Preflight | Profiles for PDF/A, PDF/X, PDF/UA, PDF/E, PDF/VT, plus fixups [M] | LATER (PDF/A only) | Validate with an external tool such as veraPDF in CI. PDF/A **claims** in XMP are not conformance: show "claims PDF/A-2b". |

Interactions: PDF/A forbids encryption and JavaScript. Removing or losing a structure tree in redaction breaks PDF/UA: update the tree, do not drop it.

---

## 7. Cross-cutting rules

| Operation | Save mode | Existing signatures |
|---|---|---|
| Fill, comment, sign, add DSS | Incremental if signed | Preserved, subject to 4.6 |
| Redact, sanitise | Full rewrite, new file | Destroyed: warn first |
| Change encryption or optimise | Full rewrite | Destroyed: warn first |
| Any, on an encrypted file | Keep the same handler and file key when incremental | As above |

Redaction and signature preservation are incompatible by design. Order: redact, sanitise, encrypt, certify/sign, timestamp.

## 8. Open items to verify
1. Current Acrobat default compatibility level (AES-128 or AES-256).
2. Exact current labels and defaults for: revocation-status inclusion, Changes Allowed values, unknown-signature icon.
3. Permission byte order in public-key envelopes.
4. EN 319 142-1 V1.3.1 Table 1 requirements, including VRI.
5. AATL redistribution terms.

## Sources
- S1: [/P bits and Perms, DEV](https://dev.to/aqsam_husnain/inside-iso-32000-pdf-encryption-owner-bitmasks-p-aes-256-key-derivation-lossless-stream-16a4), [second write-up](https://dev.to/ezrawinslow/decoding-pdf-encrypt-dictionaries-p-permission-bitmasks-and-local-rc4aes-256-unlocking-in-9l8), [security-handler issue](https://github.com/SableLang/PDF/issues/15). Normative text: [ISO 32000-2:2020](https://ia601607.us.archive.org/2/items/iso-32000-2-2020-sponsored/ISO_32000-2-2020_sponsored.pdf) (not opened)
- S2: [AEM Forms password option spec](https://help.adobe.com/en_US/AEMForms/6.1/WorkbenchHelp/WS92d06802c76abadb-1cc35bda128261a20dd-71a8.2.html), [Experience League tutorial](https://experienceleague.adobe.com/en/docs/document-cloud-learn/acrobat-learning/get-started/tools/password-protect)
- S3: [SIUE: Securing PDFs with passwords](https://kb.siue.edu/148784)
- S4: [TRU Acrobat X guide](https://www.tru.ca/__shared/assets/how_to_encrypt_a_document37251.pdf), [Mapsoft](https://mapsoft.com/posts/how-to-encrypt-pdf.html) (search summary did not attribute each level to one page)
- S5: [WPS: default encryption level](https://www.wps.com/office-quick-solution/pdf-troubleshooting/how-to-change-adobe-acrobat-s-default-encryption-level-to-256-bit/) (third party, weak)
- S6: [Adobe: certificate encryption](https://helpx.adobe.com/acrobat/current/securing-pdfs-certificates.html), [Adobe: DocumentSecurityAlgoAll](https://www.adobe.com/cn/devnet-docs/acrobatetk/tools/QuickKeys/Acrobat_DocumentSecurityAlgoAll.pdf)
- S7: [Adobe: Encrypt PDFs with certificates](https://helpx.adobe.com/uk/acrobat/using/securing-pdfs-certificates.html)
- S8: [PDFex paper](https://kops.uni-konstanz.de/handle/123456789/50112), [Black Hat slides](https://i.blackhat.com/eu-19/Thursday/eu-19-Muller-How-To-Break-PDF-Encryption-2.pdf)
- S9: [Acrobat X redaction white paper](https://www.alnd.uscourts.gov/sites/alnd/files/Using_Redaction_in_Adobe_Acrobat_X_White_Paper.pdf), [Rick's guide](https://blog.adobe.com/en/publish/2010/12/27/ricks-acrobat-x-redaction-guide), [Erin Wright](https://erinwrightwriting.com/redact-pdfs-with-adobe-acrobat-pro/)
- S10: [Adobe: Removing sensitive content](https://helpx.adobe.com/acrobat/current/removing-sensitive-content-pdfs.html), [Adobe: How to redact](https://www.adobe.com/acrobat/resources/how-to-redact-a-pdf.html), [white paper, custom patterns](https://cand.uscourts.gov/sites/default/files/wp-content/uploads/ecf/Using_Redaction_in_Adobe_Acrobat_X_White_Paper.pdf)
- S11: [Acrobat XI sanitisation tutorial](https://acrobatusers.com/assets/uploads/public_downloads/2215/adobe-acrobat-xi-pdf-sanitization-remove-hidden-data-from-pdf-files-tutorial-ue.pdf), [Actions Exchange](https://acrobatusers.com/actions-exchange/), [Adobe: Sanitize](https://helpx.adobe.com/acrobat/desktop/protect-documents/redact-pdfs/sanitize.html)
- S12: [Community: question about sanitizing](https://community.adobe.com/questions-9/question-about-sanitizing-documents-1274087) (user report)
- S13: [Bland et al., PoPETs 2023](https://petsymposium.org/popets/2023/popets-2023-0069.pdf), [arXiv](https://arxiv.org/abs/2206.02285)
- S14: [Bishop Fox: Unredacter](https://bishopfox.com/blog/unredacter-tool-never-pixelation)
- S15: [Waterloo: digital ID](https://uwaterloo.ca/school-of-social-work/sites/default/files/uploads/documents/creating-a-digital-signature.pdf), [K-State](https://entomology.k-state.edu/doc/forms/Step%20by%20Step%20Digital%20IDs%20in%20Adobe%20Acrobat.pdf) (search summary did not attribute each claim to one page)
- S16: [Adobe registry reference: Digital Signatures](https://www.adobe.com/devnet-docs/acrobatetk/tools/PrefRef/Windows/Security.html), [Customization Wizard: signatures](https://www.adobe.com/devnet-docs/acrobatetk/tools/Wizard/signatures.html)
- S17: [Adobe: Certify PDFs](https://helpx.adobe.com/acrobat/desktop/e-sign-documents/manage-digital-signatures/certify-pdfs.html), [GlobalSign: certifying vs approval](https://www.globalsign.com/en/blog/certifying-vs-approval-signatures-in-adobe), [GlobalSign: multiple signatures](https://support.globalsign.com/aatl-document/document-signing/multiple-signatures-adobe-acrobat-xi)
- S18: [Adobe: validation preferences](https://helpx.adobe.com/acrobat/desktop/e-sign-documents/manage-digital-signatures/set-preferences.html), [Adobe signature guide: planning](https://www.adobe.com/devnet-docs/acrobatetk/tools/DigSigDC/planning.html)
- S19: [ETSI EN 319 142-1 V1.3.1](https://www.etsi.org/deliver/etsi_en/319100_319199/31914201/01.03.01_60/en_31914201v010301p.pdf) (not opened; claims came via secondary summaries such as [Netlock](https://netlock.com/guides/pades))
- S20: [Adobe: Validating digital signatures](https://helpx.adobe.com/acrobat/current/validating-digital-signatures.html), [SignatureValidationKey](https://www.adobe.com/au/devnet-docs/acrobatetk/tools/QuickKeys/Acrobat_SignatureValidationKey.pdf), [Acrobat 9 guide](https://www.manualslib.com/manual/445208/Adobe-22002486.html?page=113)
- S21: [PDF signature attacks report](https://www.pdf-insecurity.org/download/report-pdf-signatures-2018.pdf), [USF](https://www.pdf-insecurity.org/signature/usf.html), [paper copy](https://cse.buffalo.edu/~wenyaoxu/courses/fall2020/CSE741_Fall2020_Ref/PDF_Signature.pdf)
- S22: [Shadow Attacks, NDSS 2021](https://www.ndss-symposium.org/wp-content/uploads/ndss2021_1B-4_24117_paper.pdf)
- S23: [PDF certification attacks report](https://pdf-insecurity.org/download/pdf-certification/report.pdf), [iText commentary](https://itextpdf.com/blog/itext-news-technical-notes/attacks-pdf-certification-and-what-you-can-do-about-them)
- S24: [Adobe: Sandbox protections](https://www.adobe.com/devnet-docs/acrobatetk/tools/AppSec/sandboxprotections.html), [Adobe: Protected View](https://helpx.adobe.com/lv/acrobat/desktop/protect-documents/use-protected-view/protect-view-mode.html)
- S25: [Adobe: Attachments as security risks](https://helpx.adobe.com/au/acrobat/using/attachments-security-risks-reader-acrobat.html), [Attachment registry reference](https://adobe.com/devnet-docs/acrobatetk/tools/PrefRef/Windows/Attachments.html)
- S26: [Adobe: Create and verify accessibility](https://helpx.adobe.com/acrobat/current/create-verify-pdf-accessibility.html), [NCDOT guide](https://connect.ncdot.gov/DigitalAccessibilityDocs/Adobe-Acrobat-PDF-Accessibility-Guide.pdf)
