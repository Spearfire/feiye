/**
 * Every command the interface offers, once. Menus, the command palette, tooltips and
 * keyboard shortcuts are all generated from this table.
 */
import { copySelection, goTo, selectAll, travel, turnPage, viewer, zoomStep, zoomTo } from "@/viewer/api"
import { adopt, change, checkForUpdate, closeTabs, confirm, openFiles, save, setPrefs, undo } from "./docs"
import { call, host } from "./host"
import { startSearch, stepHit } from "./search"
import { activeTab, get, patchTab, patchView, set, type DialogState, type LeftPanel, type PageMode, type RightPanel, type Tool } from "./store"
import type { DocState } from "./types"

export interface Action {
  id: string
  label: string
  group: "File" | "Edit" | "View" | "Go" | "Tools" | "Document" | "Help"
  /** "Ctrl+Shift+S" style. The first is shown. */
  keys?: string[]
  /** Single-key tool shortcut, active when enabled in settings. */
  letter?: string
  /** Works without an open document. */
  always?: boolean
  enabled?: () => boolean
  checked?: () => boolean
  /** Starts a new group in its menu. */
  divide?: boolean
  run: () => unknown
}

export const openDialog = (dialog: DialogState) => set({ dialog })
export const toggleLeft = (p: LeftPanel) => setPrefs({ left: get().prefs.left === p ? null : p })
export function toggleRight(p: RightPanel) {
  const right = get().prefs.right === p ? null : p
  setPrefs({ right })
  const t = activeTab()
  if (t) patchTab(t.id, { organize: right === "pages" })
  set({ tool: "select", pending: null, editing: null })
}
export const pickTool = (tool: Tool) => set((s) => ({ tool: s.tool === tool && tool !== "select" ? "select" : tool, editing: null }))

export async function setFullscreen(on: boolean) {
  await host.setFullscreen(on).catch(() => {})
  set({ fullscreen: on, reading: on })
}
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
const tool = (t: Tool, label: string, letter?: string): Action => ({
  id: `tool.${t}`, label, group: "Tools", letter, checked: () => get().tool === t, run: () => pickTool(t),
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
  { id: "file.new", label: "New blank document", group: "File", keys: ["Ctrl+N"], always: true, run: () => adopt(call<DocState>("doc.new", { width: 595.28, height: 841.89 })) },
  dialog("file.merge", "Combine files…", { kind: "merge" }, "File", { always: true }),
  { id: "file.save", label: "Save", group: "File", keys: ["Ctrl+S"], run: () => save() },
  { id: "file.save_as", label: "Save as…", group: "File", keys: ["Ctrl+Shift+S"], run: () => save(get().active, true) },
  dialog("file.export", "Export…", { kind: "export" }, "File", { keys: ["Ctrl+E"] }),
  dialog("file.optimize", "Reduce file size…", { kind: "optimize" }, "File"),
  dialog("file.print", "Print…", { kind: "print" }, "File", { keys: ["Ctrl+P"] }),
  dialog("file.properties", "Document properties…", { kind: "properties" }, "File", { keys: ["Ctrl+D"] }),
  {
    id: "file.reveal", label: "Show in folder", group: "File", enabled: () => !!activeTab()?.doc.path,
    run: () => call("platform.reveal", { path: activeTab()!.doc.path }),
  },
  {
    id: "file.revert", label: "Undo all changes", group: "File", enabled: () => !!activeTab()?.doc.undo,
    run: async () => {
      if (await confirm("Undo all changes?", "The document goes back to how it was when you opened it.", "Undo all", true)) await change("doc.revert")
    },
  },
  { id: "file.close", label: "Close", group: "File", keys: ["Ctrl+W", "Ctrl+F4"], run: () => closeTabs([get().active!]) },

  { id: "edit.undo", label: "Undo", group: "Edit", keys: ["Ctrl+Z"], enabled: () => !!activeTab()?.doc.undo, run: () => undo() },
  { id: "edit.redo", label: "Redo", group: "Edit", keys: ["Ctrl+Y", "Ctrl+Shift+Z"], enabled: () => !!activeTab()?.doc.redo, run: () => undo(true) },
  { id: "edit.copy", label: "Copy text", group: "Edit", keys: ["Ctrl+C"], enabled: () => !!activeTab()?.selection, run: copySelection },
  { id: "edit.select_all", label: "Select all text", group: "Edit", keys: ["Ctrl+A"], run: selectAll },
  { id: "edit.delete", label: "Delete selected item", group: "Edit", keys: ["Delete", "Backspace"], enabled: () => !!activeTab()?.selected.length, run: deleteSelected },
  {
    id: "edit.find", label: "Find…", group: "Edit", keys: ["Ctrl+F", "Ctrl+Shift+F"],
    run: () => {
      setPrefs({ left: "search" })
      requestAnimationFrame(() => document.querySelector<HTMLInputElement>("#find")?.select())
    },
  },
  { id: "edit.find_next", label: "Find next", group: "Edit", keys: ["F3", "Ctrl+G"], run: () => stepHit(1) },
  { id: "edit.find_prev", label: "Find previous", group: "Edit", keys: ["Shift+F3", "Ctrl+Shift+G"], run: () => stepHit(-1) },
  dialog("edit.settings", "Settings…", { kind: "settings" }, "Edit", { keys: ["Ctrl+,"], always: true }),

  { id: "view.zoom_in", label: "Zoom in", group: "View", keys: ["Ctrl+=", "Ctrl++"], run: () => zoomStep(1) },
  { id: "view.zoom_out", label: "Zoom out", group: "View", keys: ["Ctrl+-"], run: () => zoomStep(-1) },
  { id: "view.actual", label: "Actual size", group: "View", keys: ["Ctrl+1"], run: () => zoomTo(1) },
  { id: "view.fit_page", label: "Fit page", group: "View", keys: ["Ctrl+0"], checked: () => activeTab()?.view.fit === "page", run: () => (patchView({ fit: "page" }), setPrefs({ fit: "page" })) },
  { id: "view.fit_width", label: "Fit width", group: "View", keys: ["Ctrl+2"], checked: () => activeTab()?.view.fit === "width", run: () => (patchView({ fit: "width" }), setPrefs({ fit: "width" })) },
  mode("view.single", "Single page", "single"),
  mode("view.continuous", "Scrolling", "continuous"),
  mode("view.double", "Two pages", "double"),
  mode("view.double_continuous", "Two pages, scrolling", "double-continuous"),
  { id: "view.cover", label: "Show cover page on its own", group: "View", checked: () => !!activeTab()?.view.cover, run: () => patchView({ cover: !activeTab()!.view.cover }) },
  { id: "view.rotate_cw", label: "Rotate view clockwise", group: "View", keys: ["Ctrl+Shift+="], run: () => patchView({ turns: (activeTab()!.view.turns + 1) % 4 }) },
  { id: "view.rotate_ccw", label: "Rotate view counterclockwise", group: "View", keys: ["Ctrl+Shift+-"], run: () => patchView({ turns: (activeTab()!.view.turns + 3) % 4 }) },
  { id: "view.read", label: "Read mode", group: "View", keys: ["Ctrl+H"], checked: () => get().reading, run: () => set((s) => ({ reading: !s.reading })) },
  { id: "view.fullscreen", label: "Full screen", group: "View", keys: ["F11", "Ctrl+L"], checked: () => get().fullscreen, run: () => setFullscreen(!get().fullscreen) },
  { id: "view.annots", label: "Hide comments and fields", group: "View", checked: () => get().prefs.hide_annots, run: () => setPrefs({ hide_annots: !get().prefs.hide_annots }) },
  left("pages", "Page thumbnails"),
  left("outline", "Bookmarks"),
  left("search", "Search"),
  left("comments", "Comments"),
  left("attachments", "Attachments"),
  left("layers", "Layers"),
  left("signatures", "Signatures"),

  { id: "go.next", label: "Next page", group: "Go", keys: ["Ctrl+PageDown", "Ctrl+ArrowRight"], run: () => turnPage(1) },
  { id: "go.prev", label: "Previous page", group: "Go", keys: ["Ctrl+PageUp", "Ctrl+ArrowLeft"], run: () => turnPage(-1) },
  { id: "go.first", label: "First page", group: "Go", keys: ["Home"], run: () => goTo(0) },
  { id: "go.last", label: "Last page", group: "Go", keys: ["End"], run: () => goTo(Infinity) },
  dialog("go.page", "Go to page…", { kind: "goto" }, "Go", { keys: ["Ctrl+Shift+N"] }),
  { id: "go.back", label: "Previous view", group: "Go", keys: ["Alt+ArrowLeft"], enabled: () => !!activeTab()?.history.back.length, run: () => travel("back") },
  { id: "go.forward", label: "Next view", group: "Go", keys: ["Alt+ArrowRight"], enabled: () => !!activeTab()?.history.forward.length, run: () => travel("forward") },

  tool("select", "Select", "v"),
  tool("hand", "Hand", "h"),
  tool("zoom", "Zoom to area", "z"),
  tool("snapshot", "Copy an area as an image", "g"),
  right("comment", "Comment and draw"),
  right("sign", "Fill and sign"),
  right("edit", "Edit content"),
  right("pages", "Organize pages"),
  right("form", "Prepare form"),
  right("redact", "Redact, blur and pixelate"),
  right("measure", "Measure"),
  right("protect", "Protect and certify"),
  right("export", "Convert"),
  right("compare", "Compare documents"),
  tool("highlight", "Highlight", "u"),
  tool("underline", "Underline"),
  tool("strikeout", "Strike through", "k"),
  tool("squiggly", "Squiggly underline"),
  tool("note", "Sticky note", "s"),
  tool("textbox", "Text box", "x"),
  tool("callout", "Callout"),
  tool("typewriter", "Type text", "t"),
  tool("ink", "Pencil", "d"),
  tool("eraser", "Eraser", "e"),
  tool("line", "Line", "l"),
  tool("arrow", "Arrow", "a"),
  tool("square", "Rectangle", "r"),
  tool("circle", "Oval", "o"),
  tool("polygon", "Polygon"),
  tool("polyline", "Connected lines"),
  tool("cloud", "Cloud"),
  tool("redact", "Mark for redaction", "y"),

  dialog("doc.header_footer", "Header and footer…", { kind: "decor", what: "header_footer" }),
  dialog("doc.watermark", "Watermark…", { kind: "decor", what: "watermark" }),
  dialog("doc.background", "Background…", { kind: "decor", what: "background" }),
  dialog("doc.bates", "Bates numbering…", { kind: "decor", what: "bates" }),
  dialog("doc.labels", "Page labels…", { kind: "labels" }),
  dialog("doc.insert", "Insert pages…", { kind: "insert" }, "Document", { keys: ["Ctrl+Shift+I"] }),
  dialog("doc.extract", "Extract or split pages…", { kind: "extract" }),
  dialog("doc.protect", "Password protection…", { kind: "protect" }),
  dialog("doc.export_protected", "Export a protected copy…", { kind: "export", format: "pdf", protect: true }),
  { id: "doc.signature_field", label: "Add a signature field", group: "Document", run: () => pickTool("field-signature") },
  dialog("doc.timestamp", "Add a timestamp…", { kind: "timestamp" }),
  dialog("doc.sign", "Sign with a certificate…", { kind: "sign" }),
  dialog("doc.sanitize", "Remove hidden information…", { kind: "sanitize" }),
  dialog("doc.ocr", "Recognize text (OCR)…", { kind: "ocr" }),
  {
    id: "doc.flatten", label: "Flatten comments and fields", group: "Document",
    run: async () => {
      if (await confirm("Flatten this document?", "Comments and form fields become part of the page and can no longer be edited.", "Flatten")) await change("annot.flatten", { forms: true })
    },
  },

  dialog("help.palette", "Find a command…", { kind: "palette" }, "Help", { keys: ["Ctrl+K", "Ctrl+Shift+P"], always: true }),
  dialog("help.shortcuts", "Keyboard shortcuts", { kind: "shortcuts" }, "Help", { keys: ["F1"], always: true }),
  { id: "help.update", label: "Check for updates", group: "Help", always: true, run: () => checkForUpdate(true) },
  dialog("help.about", "About Feiye", { kind: "about" }, "Help", { always: true }),
]
for (const id of [
  "file.save", "file.print", "file.properties", "file.close", "edit.copy", "edit.find", "edit.settings", "view.actual", "view.single", "view.cover", "view.read",
  "panel.pages", "go.first", "go.back", "doc.labels", "doc.protect", "doc.ocr", "help.update",
]) {
  const a = actions.find((a) => a.id === id)
  if (a) a.divide = true
}
export const byId = Object.fromEntries(actions.map((a) => [a.id, a])) as Record<string, Action>
export const isEnabled = (a: Action) => (a.always || !!activeTab()) && (a.enabled?.() ?? true)
export function runAction(id: string) {
  const a = byId[id]
  if (a && isEnabled(a)) void a.run()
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
    if (get().dialog || el.closest("[role=menu], [role=dialog], [role=listbox]")) {
      if (/^(Ctrl\+(P|F|S|O|R|G)|F3|F5)$/.test(c)) e.preventDefault()
      return
    }
    if (e.key === "Escape") {
      const s = get()
      if (s.tool !== "select" || s.pending) set({ tool: "select", pending: null })
      else if (s.fullscreen) void setFullscreen(false)
      else if (s.reading) set({ reading: false })
      const t = activeTab()
      if (t) patchTab(t.id, { selected: [], selection: null })
      return
    }
    if (e.ctrlKey && e.key === "Tab") {
      e.preventDefault()
      const { tabs, active } = get()
      const i = tabs.findIndex((t) => t.id === active)
      if (tabs.length > 1) set({ active: tabs[(i + (e.shiftKey ? -1 : 1) + tabs.length) % tabs.length].id })
      return
    }
    // Never let the web view reload, print or search on its own.
    if (/^(Ctrl\+(R|P|F|G|S|O|N|D|H|L|J|U)|F5|F3|F7)$/.test(c)) e.preventDefault()
    const a = keymap.get(c)
    if (a) {
      const editing = /^(Ctrl\+(C|A|Z|Y|X|V)|Delete|Backspace|Home|End|Ctrl\+Arrow.*|Ctrl\+Shift\+Z)$/.test(c)
      if (typing && editing) return
      e.preventDefault()
      return runAction(a.id)
    }
    if (typing) return
    const v = viewer()
    const view = activeTab()?.view
    if (v && view && !e.ctrlKey && !e.altKey) {
      const paged = view.mode === "single" || view.mode === "double"
      const h = v.size().height
      const act: Record<string, () => void> = {
        PageDown: () => (paged && view.fit === "page" ? turnPage(1) : v.scrollBy(0, h * 0.9)),
        PageUp: () => (paged && view.fit === "page" ? turnPage(-1) : v.scrollBy(0, -h * 0.9)),
        " ": () => (paged && view.fit === "page" ? turnPage(e.shiftKey ? -1 : 1) : v.scrollBy(0, e.shiftKey ? -h * 0.9 : h * 0.9)),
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
export { startSearch }
