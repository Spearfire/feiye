import { toast } from "sonner"
import { selectAllPages } from "@/tools/page-selection"
import { copySelection, endEditing, goTo, selectAll, selectedText, travel, turnPage, viewer, zoomStep, zoomTo } from "@/viewer/api"
import { readAloud, useSpeech } from "@/viewer/speech"
import { canCopyItems, canPasteItems, copyItems, duplicateItems, pasteItems } from "./clipboard"
import { adopt, attempt, change, closeTabs, confirm, openFiles, save, setLockdown, setPrefs, setPrivate, settle, undo } from "./docs"
import { call, host } from "./host"
import { matchDetails } from "./details"
import { addBookmark, bookmarksFromHeadings, deletePages, duplicatePages, rotatePages, straightenPages } from "./pages"
import { startSearch, stepHit } from "./search"
import { activeTab, get, patchTab, patchView, set, splitWith, swapPanes, type DialogState, type PageMode, type Panel, type Tool } from "./store"
import type { DocState } from "./types"
import { checkHidden } from "./hidden"
import { actionOf, isOpen, shownIcons, showHistory, showPanel, togglePanel } from "./sides"
import { isDark } from "./theme"
import { checkForUpdate } from "./updates"
import { plural } from "./utils"

export interface Action {
  id: string
  label: string
  group: "File" | "Edit" | "View" | "Go" | "Tools" | "Document" | "Settings" | "Help"
  keys?: string[]
  always?: boolean
  enabled?: () => boolean
  checked?: () => boolean
  words?: string
  divide?: boolean
  run: () => unknown
}

export async function openDialog(dialog: DialogState) {
  await settle()
  set({ dialog })
}
export const pickTool = (tool: Tool) => set((s) => ({ tool: s.tool === tool && tool !== "select" ? "select" : tool, editing: null }))

export async function setFullscreen(on: boolean) {
  await host.setFullscreen(on).catch(() => {})
  set({ fullscreen: on, reading: on })
}
export async function leaveReading() {
  if (get().fullscreen) await setFullscreen(false)
  set({ reading: false })
}
async function openFind(replacing = get().replacing) {
  await leaveReading()
  showPanel("search")
  set({ replacing })
  requestAnimationFrame(() => document.querySelector<HTMLInputElement>("#find")?.select())
}
async function fillDetails() {
  const t = activeTab()
  if (!t?.fields) return
  if (!Object.keys(get().prefs.details).length) return openDialog({ kind: "details" })
  const values = matchDetails(t.fields, get().prefs.details)
  if (!values.length) return void toast.info("No empty field matches your details", { description: "Pick one under Fill and Sign and click where it should go." })
  const n = await change<number>("form.fill", { label: "Fill In My Details", values })
  if (n) toast.success(`${plural(n, "field")} filled in`, { description: "Look them over before you send the form." })
}
export async function findSelected() {
  const words = (await selectedText()).replace(/\s+/g, " ").trim()
  await leaveReading()
  showPanel("search")
  await startSearch({ text: words.slice(0, 200) })
}
const findStep = (dir: 1 | -1) => (activeTab()!.search.hits.length ? stepHit(dir) : openFind())
export async function deleteSelected() {
  const t = activeTab()
  if (!t?.selected.length) return
  const fields = t.selected.filter((s) => s.startsWith("field:")).map((s) => s.slice(6))
  const content = t.selected.filter((s) => s.startsWith("content:")).map((s) => s.slice(8))
  const annots = t.selected.filter((s) => !/^(field|content):/.test(s) && !t.annots?.find((a) => a.id === s)?.locked)
  patchTab(t.id, { selected: [] })
  if (fields.length) await change("form.delete", { ids: fields })
  if (content.length) {
    const [page, ...id] = content[0].split(":")
    await change("content.delete", { page: +page, ids: [id.join(":")] })
  }
  if (annots.length) await change("annot.delete", { ids: annots })
}

const nextTab = (dir: 1 | -1) => {
  const { tabs, active } = get()
  const i = active == null ? (dir < 0 ? 0 : -1) : tabs.findIndex((t) => t.id === active)
  endEditing()
  set({ active: tabs[(i + dir + tabs.length) % tabs.length].id })
}
const otherTabs = () => get().tabs.length > (get().active == null ? 0 : 1)

const mode = (id: string, label: string, m: PageMode): Action => ({
  id, label, group: "View", checked: () => activeTab()?.view.mode === m,
  run: () => {
    patchView({ mode: m })
    setPrefs({ mode: m })
  },
})
const tool = (t: Tool, label: string, key?: string, words?: string): Action => ({
  id: `tool.${t}`, label, group: "Tools", keys: key ? [key] : undefined, words, checked: () => get().tool === t, run: () => pickTool(t),
})
const panel = (group: Action["group"], p: Panel, label: string): Action => ({ id: actionOf(p), label, group, checked: () => isOpen(p), run: () => togglePanel(p) })
const dialog = (id: string, label: string, d: DialogState, group: Action["group"] = "Document", more: Partial<Action> = {}): Action => ({
  id, label, group, run: () => openDialog(d), ...more,
})

export const actions: Action[] = [
  { id: "file.open", label: "Open…", group: "File", keys: ["Ctrl+O"], always: true, run: () => openFiles() },
  { id: "file.new", label: "New Blank Document", group: "File", keys: ["Ctrl+N"], always: true, run: () => adopt(call<DocState>("doc.new", { width: 595.28, height: 841.89 })) },
  dialog("file.scan", "Scan to PDF…", { kind: "scan" }, "File", { always: true, words: "scanner paper twain wia" }),
  dialog("file.merge", "Merge PDFs and Files…", { kind: "merge" }, "File", { always: true, words: "combine join binder" }),
  dialog("file.batch", "Batch Actions…", { kind: "batch" }, "File", { always: true, words: "many several files folder process convert watermark redact automate wizard recipe" }),
  { id: "file.save", label: "Save", group: "File", keys: ["Ctrl+S"], run: () => save() },
  { id: "file.save_as", label: "Save As…", group: "File", keys: ["Ctrl+Shift+S"], run: () => save(get().active, true) },
  dialog("file.export", "Export…", { kind: "export" }, "File", { keys: ["Ctrl+E"], words: "convert word docx jpeg png tables csv save as other" }),
  dialog("file.collect", "Form Answers to a Spreadsheet…", { kind: "collect" }, "File", { always: true, words: "excel xlsx csv collect data table many forms responses" }),
  dialog("file.optimize", "Reduce File Size…", { kind: "optimize" }, "File", { words: "compress smaller optimize" }),
  dialog("file.print", "Print…", { kind: "print" }, "File", { keys: ["Ctrl+P"] }),
  dialog("file.properties", "Document Properties…", { kind: "properties" }, "File", { keys: ["Ctrl+D"] }),
  {
    id: "file.reveal", label: "Show in Folder", group: "File", enabled: () => !!activeTab()?.doc.path,
    run: () => call("platform.reveal", { path: activeTab()!.doc.path }),
  },
  {
    id: "file.revert", label: "Revert to Opened Version", group: "File", enabled: () => !!activeTab()?.doc.undo,
    run: async () => {
      if (await confirm("Revert to Opened Version?", "All changes since you opened the document are undone.", "Revert", true)) await change("doc.revert")
    },
  },
  { id: "file.close", label: "Close", group: "File", keys: ["Ctrl+W", "Ctrl+F4"], run: () => closeTabs([get().active!]) },

  { id: "edit.undo", label: "Undo", group: "Edit", keys: ["Ctrl+Z"], enabled: () => !!activeTab()?.doc.undo, run: () => undo() },
  { id: "edit.redo", label: "Redo", group: "Edit", keys: ["Ctrl+Y", "Ctrl+Shift+Z"], enabled: () => !!activeTab()?.doc.redo, run: () => undo(true) },
  { id: "edit.copy", label: "Copy", group: "Edit", keys: ["Ctrl+C"], enabled: () => !!activeTab()?.selection || canCopyItems(), run: () => (canCopyItems() ? copyItems() : copySelection()) },
  { id: "edit.paste", label: "Paste", group: "Edit", keys: ["Ctrl+V"], enabled: canPasteItems, run: () => pasteItems() },
  { id: "edit.duplicate", label: "Duplicate", group: "Edit", keys: ["Ctrl+Shift+V"], enabled: canCopyItems, run: duplicateItems },
  { id: "edit.select_all", label: "Select All Text", group: "Edit", keys: ["Ctrl+A"], run: () => (isOpen("pages") ? selectAllPages() : selectAll()) },
  { id: "edit.delete", label: "Delete Selected Item", group: "Edit", keys: ["Delete", "Backspace"], enabled: () => !!activeTab()?.selected.length, run: deleteSelected },
  { id: "edit.find", label: "Find…", group: "Edit", keys: ["Ctrl+F"], run: () => openFind() },
  { id: "edit.replace", label: "Find and Replace…", group: "Edit", keys: ["Ctrl+Shift+H"], words: "change text words everywhere", run: () => openFind(true) },
  dialog("edit.find_folder", "Search a Folder…", { kind: "folder" }, "Edit", { keys: ["Ctrl+Shift+F"], always: true, words: "find in files many documents directory" }),
  { id: "edit.find_next", label: "Find Next", group: "Edit", keys: ["F3", "Ctrl+G"], run: () => findStep(1) },
  { id: "edit.find_prev", label: "Find Previous", group: "Edit", keys: ["Shift+F3", "Ctrl+Shift+G"], run: () => findStep(-1) },

  { id: "view.zoom_in", label: "Zoom In", group: "View", keys: ["Ctrl+=", "Ctrl++"], run: () => zoomStep(1) },
  { id: "view.zoom_out", label: "Zoom Out", group: "View", keys: ["Ctrl+-"], run: () => zoomStep(-1) },
  dialog("view.zoom_to", "Zoom To…", { kind: "zoom" }, "View", { keys: ["Ctrl+M"], words: "percent scale magnify" }),
  { id: "view.actual", label: "Actual Size", group: "View", keys: ["Ctrl+1"], checked: () => activeTab()?.view.fit === "none" && Math.abs((viewer()?.zoom() ?? 0) - 1) < 0.001, run: () => (zoomTo(1), setPrefs({ fit: "none" })) },
  { id: "view.fit_page", label: "Fit Page", group: "View", keys: ["Ctrl+0"], checked: () => activeTab()?.view.fit === "page", run: () => {
    patchView({ fit: "page" })
    setPrefs({ fit: "page" })
    const v = activeTab()!.view
    if (v.mode === "continuous" || v.mode === "double-continuous") goTo(v.page, null, false)
  } },
  { id: "view.fit_width", label: "Fit Width", group: "View", keys: ["Ctrl+2"], checked: () => activeTab()?.view.fit === "width", run: () => (patchView({ fit: "width" }), setPrefs({ fit: "width" })) },
  mode("view.single", "Single Page", "single"),
  mode("view.continuous", "Scrolling", "continuous"),
  mode("view.double", "Two Pages", "double"),
  mode("view.double_continuous", "Two Pages, Scrolling", "double-continuous"),
  { id: "view.cover", label: "Show Cover Page on Its Own", group: "View", enabled: () => !!activeTab()?.view.mode.startsWith("double"), checked: () => !!activeTab()?.view.cover, run: () => patchView({ cover: !activeTab()!.view.cover }) },
  { id: "view.rotate_cw", label: "Rotate View Clockwise", group: "View", keys: ["Ctrl+Shift+="], run: () => patchView({ turns: (activeTab()!.view.turns + 1) % 4 }) },
  { id: "view.rotate_ccw", label: "Rotate View Counterclockwise", group: "View", keys: ["Ctrl+Shift+-"], run: () => patchView({ turns: (activeTab()!.view.turns + 3) % 4 }) },
  { id: "view.read", label: "Read Mode", group: "View", keys: ["Ctrl+H"], checked: () => get().reading, run: () => set((s) => ({ reading: !s.reading })) },
  { id: "view.read_aloud", label: "Read Aloud", group: "View", keys: ["Ctrl+Shift+U"], words: "speak voice listen text to speech narrate audio", checked: () => !!useSpeech.getState().now, run: readAloud },
  { id: "view.fullscreen", label: "Full Screen", group: "View", keys: ["F11", "Ctrl+L"], checked: () => get().fullscreen, run: () => setFullscreen(!get().fullscreen) },
  { id: "view.split", label: "Split View", group: "View", keys: ["Ctrl+\\"], words: "side by side two panes window compare", checked: () => !!get().split, run: () => splitWith(get().split ? null : get().active) },
  { id: "view.other_pane", label: "Go to the Other Pane", group: "View", keys: ["F6"], enabled: () => !!get().split, run: () => (endEditing(), swapPanes(), requestAnimationFrame(() => viewer()?.focus())) },
  { id: "view.annots", label: "Hide Comments and Fields", group: "View", checked: () => get().prefs.hide_annots, run: () => setPrefs({ hide_annots: !get().prefs.hide_annots }) },
  { id: "view.side", label: "Side Panel", group: "View", keys: ["F4"], checked: () => !!get().prefs.left, run: () => togglePanel(get().prefs.left ?? shownIcons(get().prefs, "left")[0] ?? "thumbnails") },
  { id: "view.history", label: "History", group: "View", words: "undo steps edits changes go back", enabled: () => !isOpen("compare"), checked: () => get().prefs.history && !!get().prefs[get().prefs.history_side],
    run: () => { const p = get().prefs; if (p.history && p[p.history_side]) setPrefs({ history: false }); else showHistory(p.history_side) } },
  { id: "view.history_left", label: "History on the Left", group: "View", words: "move history side right", enabled: () => !isOpen("compare"), checked: () => get().prefs.history_side === "left",
    run: () => showHistory(get().prefs.history_side === "left" ? "right" : "left") },
  panel("View", "thumbnails", "Page Thumbnails"),
  panel("View", "outline", "Bookmarks"),
  panel("View", "search", "Search"),
  panel("View", "comments", "Comments and Markup"),
  panel("View", "attachments", "Attachments"),
  panel("View", "layers", "Layers"),
  panel("View", "signatures", "Signatures"),

  { id: "go.next", label: "Next Page", group: "Go", keys: ["Ctrl+PageDown", "Ctrl+ArrowRight"], run: () => turnPage(1) },
  { id: "go.prev", label: "Previous Page", group: "Go", keys: ["Ctrl+PageUp", "Ctrl+ArrowLeft"], run: () => turnPage(-1) },
  { id: "go.first", label: "First Page", group: "Go", keys: ["Home"], run: () => goTo(0) },
  { id: "go.last", label: "Last Page", group: "Go", keys: ["End"], run: () => goTo(Infinity) },
  dialog("go.page", "Go to Page…", { kind: "goto" }, "Go", { keys: ["Ctrl+Shift+N"] }),
  { id: "go.back", label: "Previous View", group: "Go", keys: ["Alt+ArrowLeft"], enabled: () => !!activeTab()?.history.back.length, run: () => travel("back") },
  { id: "go.forward", label: "Next View", group: "Go", keys: ["Alt+ArrowRight"], enabled: () => !!activeTab()?.history.forward.length, run: () => travel("forward") },
  { id: "go.next_tab", label: "Next Tab", group: "Go", keys: ["Ctrl+Tab"], always: true, enabled: otherTabs, run: () => nextTab(1) },
  { id: "go.prev_tab", label: "Previous Tab", group: "Go", keys: ["Ctrl+Shift+Tab"], always: true, enabled: otherTabs, run: () => nextTab(-1) },

  tool("select", "Select", "V"),
  tool("hand", "Hand", "H"),
  tool("zoom", "Zoom to Area", "Z"),
  tool("snapshot", "Copy an Area as an Image", "G"),
  panel("Tools", "comment", "Comment and Draw"),
  panel("Tools", "sign", "Fill and Sign"),
  panel("Tools", "edit", "Edit Content"),
  panel("Tools", "pages", "Organize Pages"),
  panel("Tools", "form", "Prepare Form"),
  panel("Tools", "redact", "Redact, Blur and Pixelate"),
  panel("Tools", "measure", "Measure"),
  panel("Tools", "protect", "Protect and Certify"),
  panel("Tools", "export", "Convert"),
  panel("Tools", "compare", "Compare Documents"),
  tool("edit-content", "Edit Text and Pictures", undefined, "change replace fix typo move image"),
  tool("add-text", "Add Text to the Page", undefined, "insert write"),
  tool("link", "Add a Link", undefined, "hyperlink url web address"),
  tool("distance", "Measure Distance", undefined, "ruler length dimension"),
  tool("calibrate", "Set the Scale from a Known Length", undefined, "calibrate measure ruler drawing plan"),
  tool("perimeter", "Measure Perimeter", undefined, "ruler length"),
  tool("area", "Measure Area", undefined, "ruler surface square"),
  tool("angle", "Measure Angle", undefined, "ruler degrees protractor corner"),
  tool("count", "Count Things", "Q", "tally number of doors plan takeoff"),
  tool("highlight", "Highlight", "U", "mark yellow"),
  tool("underline", "Underline"),
  tool("strikeout", "Strike Through", "K"),
  tool("squiggly", "Squiggly Underline"),
  tool("note", "Sticky Note", "S"),
  tool("textbox", "Text Box", "X"),
  tool("callout", "Callout"),
  tool("typewriter", "Type Text", "T"),
  tool("check", "Check Mark", "C", "fill tick yes"),
  tool("cross", "Cross Mark", "N", "fill x no"),
  tool("dot", "Dot", "P", "fill point bullet"),
  tool("date", "Date", "W", "fill today day when"),
  tool("ink", "Pencil", "D", "draw freehand pen sketch"),
  tool("eraser", "Eraser", "E"),
  tool("line", "Line", "L"),
  tool("arrow", "Arrow", "A"),
  tool("square", "Rectangle", "R"),
  tool("circle", "Oval", "O"),
  tool("polygon", "Polygon"),
  tool("polyline", "Connected Lines"),
  tool("cloud", "Cloud"),
  tool("redact", "Mark for Redaction", "Y", "black out censor"),
  tool("blur", "Blur an Area", undefined, "hide soften"),
  tool("pixelate", "Pixelate an Area", undefined, "mosaic hide censor"),
  { id: "doc.fill_details", label: "Fill In My Details", group: "Tools", words: "autofill form name address phone email profile", enabled: () => !!activeTab()?.fields?.length, run: fillDetails },
  dialog("tool.details", "My Details…", { kind: "details" }, "Tools", { always: true, words: "autofill name address phone email profile saved" }),
  { id: "tool.sign_pad", label: "Create a Signature or Initials…", group: "Tools", words: "autograph draw sign", run: () => openDialog({ kind: "sign-pad" }) },

  dialog("doc.header_footer", "Header and Footer…", { kind: "decor", what: "header_footer" }),
  dialog("doc.watermark", "Watermark…", { kind: "decor", what: "watermark" }),
  dialog("doc.background", "Background…", { kind: "decor", what: "background" }),
  dialog("doc.bates", "Bates Numbering…", { kind: "decor", what: "bates" }),
  dialog("doc.bates_files", "Bates Numbering Across Files…", { kind: "batch", bates: true }, "Document", { always: true, words: "several many legal" }),
  dialog("doc.labels", "Page Labels…", { kind: "labels" }, "Document", { words: "numbering roman" }),
  { id: "doc.bookmark", label: "Add a Bookmark", group: "Document", keys: ["Ctrl+B"], words: "outline", run: () => addBookmark() },
  { id: "doc.headings", label: "Make Bookmarks from Headings", group: "Document", words: "outline automatic detect", run: () => bookmarksFromHeadings() },
  dialog("doc.contents", "Add a Contents Page…", { kind: "contents" }, "Document", { words: "table of contents toc index list links" }),
  { id: "doc.rotate_pages", label: "Rotate Pages Right", group: "Document", keys: ["Ctrl+Shift+R"], words: "turn", run: () => rotatePages(90) },
  { id: "doc.duplicate_pages", label: "Duplicate Pages", group: "Document", run: () => duplicatePages() },
  { id: "doc.delete_pages", label: "Delete Pages", group: "Document", keys: ["Ctrl+Shift+D"], words: "remove", enabled: () => (activeTab()?.doc.page_count ?? 0) > 1, run: () => deletePages() },
  dialog("doc.crop", "Crop Pages…", { kind: "crop" }, "Document", { words: "trim margins" }),
  dialog("doc.resize", "Change Page Size…", { kind: "resize" }, "Document", { words: "resize scale a4 letter paper" }),
  { id: "doc.straighten", label: "Straighten Scanned Pages", group: "Document", words: "deskew crooked level turn", run: () => straightenPages() },
  dialog("doc.replace", "Replace Pages…", { kind: "replace" }, "Document", { words: "swap" }),
  dialog("doc.insert", "Insert Pages…", { kind: "insert" }, "Document", { keys: ["Ctrl+Shift+I"] }),
  dialog("doc.extract", "Extract Pages…", { kind: "extract" }, "Document", { words: "save some pages" }),
  dialog("doc.split", "Split Document…", { kind: "extract", split: true }, "Document", { words: "divide separate", enabled: () => (activeTab()?.doc.page_count ?? 0) > 1 }),
  dialog("doc.protect", "Password Protection…", { kind: "protect" }, "Document", { words: "encrypt lock security permissions" }),
  dialog("doc.lock", "Lock to Certain People…", { kind: "lock" }, "Document", { words: "certificate encrypt recipients security permissions" }),
  dialog("doc.share_certificate", "Share My Certificate…", { kind: "share" }, "Document", { always: true, words: "public key cer digital id" }),
  dialog("doc.export_protected", "Export a Protected Copy…", { kind: "export", format: "pdf", protect: true }),
  { id: "doc.signature_field", label: "Add a Signature Field", group: "Document", run: () => pickTool("field-signature") },
  dialog("doc.timestamp", "Add a Timestamp…", { kind: "timestamp" }, "Document", { enabled: () => !get().prefs.lockdown }),
  dialog("doc.preserve", "Keep Signatures Checkable…", { kind: "preserve" }, "Document", { words: "long term validation ltv archive revocation proof", enabled: () => activeTab()?.facts?.signed !== false && !get().prefs.lockdown }),
  dialog("doc.sign", "Sign with a Certificate…", { kind: "sign" }),
  dialog("doc.sanitize", "Remove Metadata…", { kind: "sanitize" }, "Document", { words: "hidden information clean privacy", enabled: () => activeTab()?.facts?.hidden !== false }),
  { id: "doc.hidden", label: "Check for Hidden Text", group: "Document", words: "prompt injection poisoned ai invisible white tiny fake security", run: () => checkHidden() },
  dialog("doc.inks", "Ink Preview…", { kind: "inks" }, "Document", { words: "separations cmyk plates spot color press print shop overprint coverage" }),
  dialog("doc.access", "Accessibility…", { kind: "access" }, "Document", { words: "tags screen reader alt text description structure language ua" }),
  dialog("doc.ocr", "Recognize Text (OCR)…", { kind: "ocr" }, "Document", { words: "scan searchable" }),
  {
    id: "doc.flatten", label: "Flatten Comments and Fields", group: "Document", enabled: () => !!(activeTab()?.annots?.length || activeTab()?.fields?.length),
    run: async () => {
      if (await confirm("Flatten This Document?", "Comments and form fields become part of the page and can no longer be edited.", "Flatten")) await change("annot.flatten", { forms: true })
    },
  },

  dialog("settings.open", "All Settings…", { kind: "settings" }, "Settings", { keys: ["Ctrl+,"], always: true, words: "preferences options configure colors features" }),
  { id: "settings.dark", label: "Dark Mode", group: "Settings", always: true, words: "theme light night", checked: () => isDark(get().prefs.theme), run: () => setPrefs({ theme: isDark(get().prefs.theme) ? "light" : "dark" }) },
  { id: "settings.updates", label: "Get Updates Automatically", group: "Settings", always: true, words: "turn off disable stop automatic updates notifications",
    enabled: () => !get().prefs.lockdown && !get().prefs.managed.includes("update_check"), checked: () => get().prefs.update_check, run: () => setPrefs({ update_check: !get().prefs.update_check }) },
  { id: "settings.lockdown", label: "Lockdown Mode", group: "Settings", always: true, words: "offline air gap airgapped airplane internet network private security", enabled: () => !get().prefs.managed.includes("lockdown"), checked: () => get().prefs.lockdown, run: () => setLockdown(!get().prefs.lockdown) },
  { id: "settings.private", label: "Private Mode", group: "Settings", always: true, words: "incognito traces recent files clipboard history privacy", enabled: () => !get().prefs.managed.includes("private"), checked: () => get().prefs.private, run: () => setPrivate(!get().prefs.private) },
  { id: "settings.hide_screen", label: "Hide from Screen Sharing", group: "Settings", always: true, words: "screenshot recording capture meeting privacy", enabled: () => !get().prefs.managed.includes("hide_screen"), checked: () => get().prefs.hide_screen, run: () => setPrefs({ hide_screen: !get().prefs.hide_screen }) },

  dialog("help.palette", "Search Commands…", { kind: "palette" }, "Help", { keys: ["Ctrl+K", "Ctrl+Shift+P"], always: true, words: "find a command", enabled: () => get().prefs.palette }),
  dialog("help.shortcuts", "Keyboard Shortcuts", { kind: "shortcuts" }, "Help", { keys: ["F1"], always: true, words: "keybinds hotkeys keys change customize" }),
  { id: "help.update", label: "Check for Updates", group: "Help", always: true, enabled: () => !get().prefs.lockdown, run: () => checkForUpdate(true) },
  dialog("help.about", "About Feiye", { kind: "about" }, "Help", { always: true }),
]
for (const id of [
  "doc.bookmark", "doc.rotate_pages", "doc.insert", "edit.delete", "file.save", "file.print", "file.properties", "file.close", "edit.copy", "edit.find", "settings.dark", "view.actual", "view.single", "view.cover", "view.read",
  "panel.pages", "go.first", "go.back", "go.next_tab", "doc.labels", "doc.protect", "doc.ocr", "help.update",
]) {
  const a = actions.find((a) => a.id === id)
  if (a) a.divide = true
}
export const byId = Object.fromEntries(actions.map((a) => [a.id, a])) as Record<string, Action>
export const isEnabled = (a: Action) => (a.always || !!activeTab()) && (a.enabled?.() ?? true)
export function runAction(id: string) {
  const a = byId[id]
  if (a && isEnabled(a)) void attempt(async () => a.run())
}
