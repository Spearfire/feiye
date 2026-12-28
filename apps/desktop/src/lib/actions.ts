/**
 * Every command the interface offers, once. Menus, the command palette, tooltips and
 * keyboard shortcuts are all generated from this table.
 */
import { selectAllPages } from "@/tools/page-selection"
import { copySelection, endEditing, goTo, selectAll, selectedText, travel, turnPage, viewer, zoomStep, zoomTo } from "@/viewer/api"
import { canCopyItems, canPasteItems, copyItems, duplicateItems, nudgeItems, pasteItems } from "./clipboard"
import { adopt, attempt, change, closeTabs, confirm, openFiles, save, setLockdown, setPrefs, settle, undo } from "./docs"
import { call, host } from "./host"
import { addBookmark, deletePages, duplicatePages, rotatePages } from "./pages"
import { startSearch, stepHit } from "./search"
import { activeTab, get, patchTab, patchView, set, splitWith, swapPanes, type DialogState, type LeftPanel, type PageMode, type RightPanel, type Tool } from "./store"
import type { DocState } from "./types"
import { isDark } from "./theme"
import { checkForUpdate } from "./updates"

export interface Action {
  id: string
  label: string
  group: "File" | "Edit" | "View" | "Go" | "Tools" | "Document" | "Settings" | "Help"
  /** "Ctrl+Shift+S" style. The first is shown. */
  keys?: string[]
  /** Single-key tool shortcut, active when enabled in settings. */
  letter?: string
  /** Works without an open document. */
  always?: boolean
  enabled?: () => boolean
  checked?: () => boolean
  /** Other names people look for in the command search. */
  words?: string
  /** Starts a new group in its menu. */
  divide?: boolean
  run: () => unknown
}

export async function openDialog(dialog: DialogState) {
  await settle()
  set({ dialog })
}
export const toggleLeft = (p: LeftPanel) => setPrefs({ left: get().prefs.left === p ? null : p })
export function toggleRight(p: RightPanel) {
  const right = get().prefs.right === p ? null : p
  setPrefs({ right })
  // These two fill the middle by themselves.
  set({ tool: "select", pending: null, editing: null, ...((right === "pages" || right === "compare") && { split: null }) })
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
async function openFind() {
  // Its panel is hidden while reading.
  await leaveReading()
  setPrefs({ left: "search" })
  requestAnimationFrame(() => document.querySelector<HTMLInputElement>("#find")?.select())
}
/** Looks for the selected words. */
export async function findSelected() {
  const words = (await selectedText()).replace(/\s+/g, " ").trim()
  await leaveReading()
  setPrefs({ left: "search" })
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

const mode = (id: string, label: string, m: PageMode): Action => ({
  id, label, group: "View", checked: () => activeTab()?.view.mode === m,
  run: () => {
    patchView({ mode: m })
    setPrefs({ mode: m })
  },
})
const tool = (t: Tool, label: string, letter?: string, words?: string): Action => ({
  id: `tool.${t}`, label, group: "Tools", letter, words, checked: () => get().tool === t, run: () => pickTool(t),
})
const left = (p: LeftPanel, label: string): Action => ({
  id: `panel.${p}`, label, group: "View", checked: () => get().prefs.left === p, run: () => toggleLeft(p),
})
const right = (p: RightPanel, label: string): Action => ({
  id: `open.${p}`, label, group: "Tools", checked: () => get().prefs.right === p, run: () => toggleRight(p),
})
const dialog = (id: string, label: string, d: DialogState, group: Action["group"] = "Document", more: Partial<Action> = {}): Action => ({
  id, label, group, run: () => openDialog(d), ...more,
})

export const actions: Action[] = [
  { id: "file.open", label: "Open…", group: "File", keys: ["Ctrl+O"], always: true, run: () => openFiles() },
  { id: "file.new", label: "New Blank Document", group: "File", keys: ["Ctrl+N"], always: true, run: () => adopt(call<DocState>("doc.new", { width: 595.28, height: 841.89 })) },
  dialog("file.merge", "Merge PDFs and Files…", { kind: "merge" }, "File", { always: true, words: "combine join binder" }),
  dialog("file.batch", "Batch Actions…", { kind: "batch" }, "File", { always: true, words: "many several files folder process convert watermark automate wizard" }),
  { id: "file.save", label: "Save", group: "File", keys: ["Ctrl+S"], run: () => save() },
  { id: "file.save_as", label: "Save As…", group: "File", keys: ["Ctrl+Shift+S"], run: () => save(get().active, true) },
  dialog("file.export", "Export…", { kind: "export" }, "File", { keys: ["Ctrl+E"], words: "convert word docx jpeg png tables csv save as other" }),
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
  { id: "edit.select_all", label: "Select All Text", group: "Edit", keys: ["Ctrl+A"], run: () => (get().prefs.right === "pages" ? selectAllPages() : selectAll()) },
  { id: "edit.delete", label: "Delete Selected Item", group: "Edit", keys: ["Delete", "Backspace"], enabled: () => !!activeTab()?.selected.length, run: deleteSelected },
  { id: "edit.find", label: "Find…", group: "Edit", keys: ["Ctrl+F", "Ctrl+Shift+F"], run: openFind },
  { id: "edit.find_next", label: "Find Next", group: "Edit", keys: ["F3", "Ctrl+G"], run: () => findStep(1) },
  { id: "edit.find_prev", label: "Find Previous", group: "Edit", keys: ["Shift+F3", "Ctrl+Shift+G"], run: () => findStep(-1) },

  { id: "view.zoom_in", label: "Zoom In", group: "View", keys: ["Ctrl+=", "Ctrl++"], run: () => zoomStep(1) },
  { id: "view.zoom_out", label: "Zoom Out", group: "View", keys: ["Ctrl+-"], run: () => zoomStep(-1) },
  dialog("view.zoom_to", "Zoom To…", { kind: "zoom" }, "View", { keys: ["Ctrl+M"], words: "percent scale magnify" }),
  { id: "view.actual", label: "Actual Size", group: "View", keys: ["Ctrl+1"], checked: () => activeTab()?.view.fit === "none" && Math.abs((viewer()?.zoom() ?? 0) - 1) < 0.001, run: () => (zoomTo(1), setPrefs({ fit: "none" })) },
  { id: "view.fit_page", label: "Fit Page", group: "View", keys: ["Ctrl+0"], checked: () => activeTab()?.view.fit === "page", run: () => {
    patchView({ fit: "page" })
    setPrefs({ fit: "page" })
    // While scrolling, show the whole of one page rather than parts of two.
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
  { id: "view.fullscreen", label: "Full Screen", group: "View", keys: ["F11", "Ctrl+L"], checked: () => get().fullscreen, run: () => setFullscreen(!get().fullscreen) },
  { id: "view.split", label: "Split View", group: "View", keys: ["Ctrl+\\"], words: "side by side two panes window compare", checked: () => !!get().split, run: () => splitWith(get().split ? null : get().active) },
  { id: "view.other_pane", label: "Go to the Other Pane", group: "View", keys: ["F6"], enabled: () => !!get().split, run: () => (endEditing(), swapPanes(), requestAnimationFrame(() => viewer()?.focus())) },
  { id: "view.annots", label: "Hide Comments and Fields", group: "View", checked: () => get().prefs.hide_annots, run: () => setPrefs({ hide_annots: !get().prefs.hide_annots }) },
  { id: "view.side", label: "Side Panel", group: "View", keys: ["F4"], checked: () => !!get().prefs.left, run: () => toggleLeft(get().prefs.left ?? "pages") },
  { id: "view.history", label: "History", group: "View", words: "undo steps edits changes go back", checked: () => get().prefs.history, run: () => setPrefs({ history: !get().prefs.history }) },
  left("pages", "Page Thumbnails"),
  left("outline", "Bookmarks"),
  left("search", "Search"),
  left("comments", "Comments"),
  left("attachments", "Attachments"),
  left("layers", "Layers"),
  left("signatures", "Signatures"),

  { id: "go.next", label: "Next Page", group: "Go", keys: ["Ctrl+PageDown", "Ctrl+ArrowRight"], run: () => turnPage(1) },
  { id: "go.prev", label: "Previous Page", group: "Go", keys: ["Ctrl+PageUp", "Ctrl+ArrowLeft"], run: () => turnPage(-1) },
  { id: "go.first", label: "First Page", group: "Go", keys: ["Home"], run: () => goTo(0) },
  { id: "go.last", label: "Last Page", group: "Go", keys: ["End"], run: () => goTo(Infinity) },
  dialog("go.page", "Go to Page…", { kind: "goto" }, "Go", { keys: ["Ctrl+Shift+N"] }),
  { id: "go.back", label: "Previous View", group: "Go", keys: ["Alt+ArrowLeft"], enabled: () => !!activeTab()?.history.back.length, run: () => travel("back") },
  { id: "go.forward", label: "Next View", group: "Go", keys: ["Alt+ArrowRight"], enabled: () => !!activeTab()?.history.forward.length, run: () => travel("forward") },

  tool("select", "Select", "v"),
  tool("hand", "Hand", "h"),
  tool("zoom", "Zoom to Area", "z"),
  tool("snapshot", "Copy an Area as an Image", "g"),
  right("comment", "Comment and Draw"),
  right("sign", "Fill and Sign"),
  right("edit", "Edit Content"),
  right("pages", "Organize Pages"),
  right("form", "Prepare Form"),
  right("redact", "Redact, Blur and Pixelate"),
  right("measure", "Measure"),
  right("protect", "Protect and Certify"),
  right("export", "Convert"),
  right("compare", "Compare Documents"),
  tool("edit-content", "Edit Text and Pictures", undefined, "change replace fix typo move image"),
  tool("add-text", "Add Text to the Page", undefined, "insert write"),
  tool("link", "Add a Link", undefined, "hyperlink url web address"),
  tool("distance", "Measure Distance", undefined, "ruler length dimension"),
  tool("calibrate", "Set the Scale from a Known Length", undefined, "calibrate measure ruler drawing plan"),
  tool("perimeter", "Measure Perimeter", undefined, "ruler length"),
  tool("area", "Measure Area", undefined, "ruler surface square"),
  tool("angle", "Measure Angle", undefined, "ruler degrees protractor corner"),
  tool("highlight", "Highlight", "u", "mark yellow"),
  tool("underline", "Underline"),
  tool("strikeout", "Strike Through", "k"),
  tool("squiggly", "Squiggly Underline"),
  tool("note", "Sticky Note", "s"),
  tool("textbox", "Text Box", "x"),
  tool("callout", "Callout"),
  tool("typewriter", "Type Text", "t"),
  tool("ink", "Pencil", "d", "draw freehand pen sketch"),
  tool("eraser", "Eraser", "e"),
  tool("line", "Line", "l"),
  tool("arrow", "Arrow", "a"),
  tool("square", "Rectangle", "r"),
  tool("circle", "Oval", "o"),
  tool("polygon", "Polygon"),
  tool("polyline", "Connected Lines"),
  tool("cloud", "Cloud"),
  tool("redact", "Mark for Redaction", "y", "black out censor"),
  tool("blur", "Blur an Area", undefined, "hide soften"),
  tool("pixelate", "Pixelate an Area", undefined, "mosaic hide censor"),
  { id: "tool.sign_pad", label: "Create a Signature or Initials…", group: "Tools", words: "autograph draw sign", run: () => openDialog({ kind: "sign-pad" }) },

  dialog("doc.header_footer", "Header and Footer…", { kind: "decor", what: "header_footer" }),
  dialog("doc.watermark", "Watermark…", { kind: "decor", what: "watermark" }),
  dialog("doc.background", "Background…", { kind: "decor", what: "background" }),
  dialog("doc.bates", "Bates Numbering…", { kind: "decor", what: "bates" }),
  dialog("doc.bates_files", "Bates Numbering Across Files…", { kind: "batch", bates: true }, "Document", { always: true, words: "several many legal" }),
  dialog("doc.labels", "Page Labels…", { kind: "labels" }, "Document", { words: "numbering roman" }),
  { id: "doc.bookmark", label: "Add a Bookmark", group: "Document", keys: ["Ctrl+B"], words: "outline", run: () => addBookmark() },
  { id: "doc.rotate_pages", label: "Rotate Pages Right", group: "Document", keys: ["Ctrl+Shift+R"], words: "turn", run: () => rotatePages(90) },
  { id: "doc.duplicate_pages", label: "Duplicate Pages", group: "Document", run: () => duplicatePages() },
  { id: "doc.delete_pages", label: "Delete Pages", group: "Document", keys: ["Ctrl+Shift+D"], words: "remove", enabled: () => (activeTab()?.doc.page_count ?? 0) > 1, run: () => deletePages() },
  dialog("doc.crop", "Crop Pages…", { kind: "crop" }, "Document", { words: "trim margins" }),
  dialog("doc.resize", "Change Page Size…", { kind: "resize" }, "Document", { words: "resize scale a4 letter paper" }),
  dialog("doc.replace", "Replace Pages…", { kind: "replace" }, "Document", { words: "swap" }),
  dialog("doc.insert", "Insert Pages…", { kind: "insert" }, "Document", { keys: ["Ctrl+Shift+I"] }),
  dialog("doc.extract", "Extract Pages…", { kind: "extract" }, "Document", { words: "save some pages" }),
  dialog("doc.split", "Split Document…", { kind: "extract", split: true }, "Document", { words: "divide separate", enabled: () => (activeTab()?.doc.page_count ?? 0) > 1 }),
  dialog("doc.protect", "Password Protection…", { kind: "protect" }, "Document", { words: "encrypt lock security permissions" }),
  dialog("doc.export_protected", "Export a Protected Copy…", { kind: "export", format: "pdf", protect: true }),
  { id: "doc.signature_field", label: "Add a Signature Field", group: "Document", run: () => pickTool("field-signature") },
  dialog("doc.timestamp", "Add a Timestamp…", { kind: "timestamp" }, "Document", { enabled: () => !get().prefs.lockdown }),
  dialog("doc.sign", "Sign with a Certificate…", { kind: "sign" }),
  dialog("doc.sanitize", "Remove Metadata…", { kind: "sanitize" }, "Document", { words: "hidden information clean privacy", enabled: () => activeTab()?.facts?.hidden !== false }),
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
    enabled: () => !get().prefs.lockdown, checked: () => get().prefs.update_check, run: () => setPrefs({ update_check: !get().prefs.update_check }) },
  { id: "settings.lockdown", label: "Lockdown Mode", group: "Settings", always: true, words: "offline air gap airgapped airplane internet network private security", checked: () => get().prefs.lockdown, run: () => setLockdown(!get().prefs.lockdown) },

  dialog("help.palette", "Search Commands…", { kind: "palette" }, "Help", { keys: ["Ctrl+K", "Ctrl+Shift+P"], always: true, words: "find a command", enabled: () => get().prefs.palette }),
  dialog("help.shortcuts", "Keyboard Shortcuts", { kind: "shortcuts" }, "Help", { keys: ["F1"], always: true }),
  { id: "help.update", label: "Check for Updates", group: "Help", always: true, enabled: () => !get().prefs.lockdown, run: () => checkForUpdate(true) },
  dialog("help.about", "About Feiye", { kind: "about" }, "Help", { always: true }),
]
for (const id of [
  "doc.bookmark", "doc.rotate_pages", "doc.insert", "edit.delete", "file.save", "file.print", "file.properties", "file.close", "edit.copy", "edit.find", "settings.dark", "view.actual", "view.single", "view.cover", "view.read",
  "panel.pages", "go.first", "go.back", "doc.labels", "doc.protect", "doc.ocr", "help.update",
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

/** "Ctrl+Shift+S" for a keyboard event. */
function chord(e: KeyboardEvent) {
  const parts = []
  if (e.ctrlKey || e.metaKey) parts.push("Ctrl")
  if (e.altKey) parts.push("Alt")
  let key = e.key.length === 1 ? e.key.toUpperCase() : e.key
  if (e.code === "Equal" && e.shiftKey) key = "="
  if (e.code === "Minus") key = "-"
  if (e.shiftKey && key !== "+") parts.push("Shift")
  return [...parts, key].join("+")
}
const keymap = new Map(actions.flatMap((a) => (a.keys ?? []).map((k) => [k, a] as const)))
const letters = new Map(actions.filter((a) => a.letter).map((a) => [a.letter!, a]))

export function installShortcuts() {
  addEventListener("keydown", (e) => {
    const el = e.target as HTMLElement
    const typing = el.matches("input, textarea, select, [contenteditable]")
    const c = chord(e)
    // Never let the web view reload, zoom, print or search on its own.
    if (/^(Ctrl\+([RPFGSONDHLJUBMEK0=+-]|F5)|Ctrl\+Shift\+[RIDPGSFN=+-]|(Shift\+)?F5|F3|F7)$/.test(c)) e.preventDefault()
    if (get().dialog || get().ask || el.closest("[role=menu], [role=dialog], [role=listbox]:not([data-shortcuts])")) return
    if (e.key === "Escape") {
      const s = get()
      if (s.tool !== "select" || s.pending) set({ tool: "select", pending: null })
      else if (s.reading || s.fullscreen) void leaveReading()
      const t = activeTab()
      if (t) patchTab(t.id, { selected: [], selection: null })
      return
    }
    if (e.ctrlKey && e.key === "Tab") {
      e.preventDefault()
      const { tabs, active } = get()
      // From the start page, forward is the first document and backward the last.
      const i = active == null ? (e.shiftKey ? 0 : -1) : tabs.findIndex((t) => t.id === active)
      endEditing()
      if (tabs.length > (active == null ? 0 : 1)) set({ active: tabs[(i + (e.shiftKey ? -1 : 1) + tabs.length) % tabs.length].id })
      return
    }
    const a = keymap.get(c)
    if (a) {
      const editing = /^(Ctrl\+(C|A|Z|Y|X|V|B)|Delete|Backspace|Home|End|Ctrl\+Arrow.*|Ctrl\+Shift\+Z)$/.test(c)
      if (typing && editing) return
      e.preventDefault()
      return runAction(a.id)
    }
    if (typing) return
    const step = e.shiftKey ? 10 : 1
    const nudge = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key]
    if (nudge && !e.ctrlKey && !e.altKey && !el.closest("[data-panel], [data-bar]") && nudgeItems(nudge[0], nudge[1])) return e.preventDefault()
    // Focused controls keep the keys they understand.
    if (e.key === " " && el.closest("button, a, [role=button], [role=checkbox], [role=radio]")) return
    if (e.key.startsWith("Arrow") && el.closest("[role=tab], [role=radio], [role=slider], [role=toolbar] [role=radiogroup]")) return
    const v = viewer()
    const view = activeTab()?.view
    if (v && view && !e.ctrlKey && !e.altKey) {
      const paged = view.mode === "single" || view.mode === "double"
      const h = v.size().height
      const leaf = (dir: 1 | -1) => (paged && v.atEdge(dir) ? turnPage(dir, true) : v.scrollBy(0, dir * h * 0.9))
      const act: Record<string, () => void> = {
        PageDown: () => leaf(1),
        PageUp: () => leaf(-1),
        " ": () => leaf(e.shiftKey ? -1 : 1),
        ArrowDown: () => v.scrollBy(0, 60),
        ArrowUp: () => v.scrollBy(0, -60),
        ArrowRight: () => (paged ? turnPage(1) : v.scrollBy(60, 0)),
        ArrowLeft: () => (paged ? turnPage(-1) : v.scrollBy(-60, 0)),
      }
      if (act[e.key] && !el.closest("[data-panel]")) {
        e.preventDefault()
        return act[e.key]()
      }
      const l = !e.shiftKey && get().prefs.single_keys && letters.get(e.key.toLowerCase())
      if (l) runAction(l.id)
    }
  })
  addEventListener("contextmenu", (e) => {
    if (!(e.target as Element).closest("input, textarea, [data-context]")) e.preventDefault()
  })
}
