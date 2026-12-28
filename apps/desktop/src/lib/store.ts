import { create } from "zustand"
import { roughGeometry } from "./geometry"
import type { Update } from "./host"
import type {
  Align, Annot, AnnotKind, Color, DocState, Field, Font, Geometry, LineEnd, Point, RecentFile, SearchHit,
} from "./types"

export type LeftPanel = "pages" | "outline" | "search" | "comments" | "attachments" | "layers" | "signatures"
export type RightPanel = "comment" | "sign" | "form" | "edit" | "pages" | "redact" | "measure" | "protect" | "export" | "compare"
export type PageMode = "single" | "continuous" | "double" | "double-continuous"
export type Fit = "width" | "page" | "none"
export type Tool =
  | "select" | "hand" | "snapshot" | "zoom" | "eraser" | "link" | "add-text" | "add-image" | "edit-content" | "crop"
  | "blur" | "pixelate" | "blackout" | "whiteout" | "signature-field" | "calibrate" | "check" | "cross" | "dot" | "signature" | "initials" | "date"
  | `field-${Field["kind"]}`
  | AnnotKind

export interface View {
  mode: PageMode
  /** Show the first page on its own in two-page modes. */
  cover: boolean
  zoom: number
  fit: Fit
  turns: number
  /** Page the reader is on. */
  page: number
}
export interface Selection {
  /** [page, character] */
  anchor: [number, number]
  focus: [number, number]
}
export interface Search {
  text: string
  match_case: boolean
  whole_word: boolean
  regex: boolean
  hits: SearchHit[]
  current: number
  running: boolean
  done: number
}
interface Facts {
  signed: boolean
  pictures: boolean
  /** Metadata of any kind. */
  hidden: boolean
}
export interface Tab {
  id: number
  doc: DocState
  geometry: Geometry[]
  /** False until exact page boxes have been read. */
  exact: boolean
  view: View
  annots: Annot[] | null
  /** Page names, when they are not simply 1, 2, 3. */
  labels: string[] | null
  fields: Field[] | null
  /** What there is to work on. Null until it has been looked for. */
  facts: Facts | null
  selection: Selection | null
  selected: string[]
  search: Search
  /** Back/forward positions. */
  history: { back: number[]; forward: number[] }
}
export interface Style {
  color: Color
  fill: Color | null
  opacity: number
  width: number
  dash: Annot["dash"]
  line_ends: [LineEnd, LineEnd]
  font: Font
  font_size: number
  text_color: Color
  align: Align
  /** Of stamps, in degrees. */
  rotation: number
}
export interface Prefs {
  theme: "system" | "light" | "dark"
  paper: "normal" | "night" | "sepia"
  author: string
  mode: PageMode
  fit: Fit
  left: LeftPanel | null
  right: RightPanel | null
  restore: boolean
  update_check: boolean
  /** Stay off the internet. The engine enforces it. */
  lockdown: boolean
  highlight_fields: boolean
  single_keys: boolean
  units: "mm" | "in" | "pt"
  styles: Partial<Record<string, Partial<Style>>>
  measure: { scale: number; unit: string; precision: number }
  /** Measurements start and end on the lines and corners of the drawing. */
  snap: boolean
  hide_annots: boolean
  /** Keep the tool after one use. */
  sticky: boolean
  /** Stamps are pasted where the pointer is, like everything else, instead of in their old place. */
  stamps_at_cursor: boolean
  /** Dragging a thumbnail moves its page. */
  drag_pages: boolean
  colors: Colors
  /** Parts of the window that can be left out. */
  palette: boolean
  theme_button: boolean
  status_bar: boolean
  selection_bar: boolean
  /** The floating list of edits, and the bottom corner it sits in. */
  history: boolean
  history_side: "left" | "right"
  history_folded: boolean
  hidden_tools: RightPanel[]
  /** Confirms the time of signatures. Empty for none. */
  timestamp_server: string
  /** The Comments panel shows only what somebody wrote, or everything added to the pages. */
  comments: "written" | "all"
}
/** Colours on the page that belong to the app and not to the document. */
export interface Colors {
  /** Selected text. */
  text: Color
  /** Frames and handles of what is selected or being drawn. */
  frame: Color
  /** Form fields waiting to be filled in. */
  fields: Color
  /** What a search found. */
  hits: Color
}
export const defaultColors: Colors = { text: "#a7d8cd", frame: "#155dfc", fields: "#8fc7ff", hits: "#fff085" }
export const defaultPrefs: Prefs = {
  theme: "system",
  paper: "normal",
  author: "",
  mode: "continuous",
  fit: "width",
  left: "pages",
  right: null,
  restore: true,
  update_check: true,
  lockdown: false,
  highlight_fields: true,
  single_keys: true,
  units: "mm",
  styles: {},
  measure: { scale: 25.4 / 72, unit: "mm", precision: 1 },
  snap: true,
  hide_annots: false,
  sticky: false,
  stamps_at_cursor: false,
  drag_pages: true,
  colors: defaultColors,
  palette: true,
  theme_button: true,
  status_bar: true,
  selection_bar: true,
  history: true,
  history_side: "right",
  history_folded: false,
  hidden_tools: [],
  timestamp_server: "http://timestamp.digicert.com",
  comments: "written",
}

const base: Style = {
  color: "#dc2626",
  fill: null,
  opacity: 1,
  width: 2,
  dash: "solid",
  line_ends: ["none", "none"],
  font: { family: "sans", bold: false, italic: false },
  font_size: 12,
  text_color: "#111827",
  align: "left",
  rotation: 0,
}
const toolDefaults: Partial<Record<string, Partial<Style>>> = {
  highlight: { color: "#fde047" },
  underline: { color: "#16a34a" },
  squiggly: { color: "#ea580c" },
  note: { color: "#facc15" },
  caret: { color: "#2563eb" },
  replace: { color: "#2563eb" },
  textbox: { color: "#94a3b8", fill: "#ffffff", width: 1 },
  callout: { color: "#dc2626", fill: "#ffffff", width: 1 },
  typewriter: { width: 0 },
  "add-text": { width: 0 },
  arrow: { line_ends: ["none", "closed_arrow"] },
  calibrate: { color: "#111827", width: 1, line_ends: ["butt", "butt"] },
  distance: { color: "#2563eb", width: 1, line_ends: ["butt", "butt"] },
  perimeter: { color: "#2563eb", width: 1 },
  area: { color: "#2563eb", width: 1, fill: "#dbeafe", opacity: 0.6 },
  angle: { color: "#2563eb", width: 1 },
  redact: { color: "#dc2626", fill: "#000000" },
  check: { color: "#111827" },
  cross: { color: "#111827" },
  dot: { color: "#111827" },
  signature: { color: "#1e3a8a" },
}
export const styleFor = (prefs: Prefs, tool: string): Style => ({ ...base, ...toolDefaults[tool], ...prefs.styles[tool] })

interface JobInfo {
  id: string
  /** The document it works on, if only one. */
  doc?: number
  label: string
  done: number
  total: number
  /** Over soon, and waited for where it matters. */
  brief: boolean
}
export type DialogState =
  | null
  | { kind: "print" | "settings" | "shortcuts" | "about" | "properties" | "palette" | "goto" | "protect" | "timestamp" | "sanitize" | "optimize" | "merge" | "ocr" | "sign-pad" | "insert" | "labels" | "crop" | "resize" | "replace" | "zoom" }
  | { kind: "batch"; bates?: boolean }
  | { kind: "extract"; split?: boolean }
  | { kind: "export"; format?: string; protect?: boolean }
  | { kind: "decor"; what: "header_footer" | "watermark" | "background" | "bates" }
  | { kind: "sign"; page?: number; rect?: [number, number, number, number]; field?: string; certify?: boolean }
  | { kind: "link"; page: number; rect: [number, number, number, number]; id?: string }
  | { kind: "calibrate"; length: number }
  | { kind: "access" }
  | { kind: "field"; id: string }
  | { kind: "update"; update: Update }

/** Questions the app waits on. They appear above any dialog, one after the other. */
export type AskState =
  | { kind: "password"; path: string; wrong: boolean; resolve: (pw: string | null) => void }
  | { kind: "unsaved"; names: string[]; resolve: (r: "save" | "discard" | "cancel") => void }
  | { kind: "confirm"; title: string; body: string; action: string; danger?: boolean; resolve: (ok: boolean) => void }
  | { kind: "redactions"; name: string; count: number; resolve: (r: "apply" | "keep" | "cancel") => void }
  | { kind: "recover"; names: string[]; resolve: (ok: boolean) => void }

interface State {
  tabs: Tab[]
  active: number | null
  /**
   * Split view: the pane that is not in use. The pane in use is always the active tab, so
   * commands, panels and tools need not know about splitting. Clicking a pane swaps the two.
   */
  split: { id: number; view: View; side: "left" | "right" } | null
  tool: Tool
  prefs: Prefs
  recent: RecentFile[]
  dialog: DialogState
  ask: AskState | null
  /** Text is being typed on the page and not stored yet. */
  typing: boolean
  /** Copied comments. */
  clip: { doc: number; ids: string[]; /** Where it was pasted last, and how often. */ at: string; times: number } | null
  jobs: JobInfo[]
  reading: boolean
  fullscreen: boolean
  /** Image waiting to be placed by the signature/stamp/add-image tool. */
  pending: { image_path?: string; image_data?: string; stamp?: string; aspect?: number } | null
  /** Open inline text editor on the page. */
  editing: { page: number; annot?: string; content?: string; at?: Point } | null
}
export const useStore = create<State>(() => ({
  tabs: [],
  active: null,
  split: null,
  tool: "select",
  prefs: defaultPrefs,
  recent: [],
  dialog: null,
  ask: null,
  typing: false,
  clip: null,
  jobs: [],
  reading: false,
  fullscreen: false,
  pending: null,
  editing: null,
}))
export const set = useStore.setState
export const get = useStore.getState

export const useTab = () => useStore((s) => s.tabs.find((t) => t.id === s.active) ?? null)
export const activeTab = () => get().tabs.find((t) => t.id === get().active) ?? null
export const tabById = (id: number) => get().tabs.find((t) => t.id === id) ?? null

export function patchTab(id: number, patch: Partial<Tab> | ((t: Tab) => Partial<Tab>)) {
  set((s) => ({ tabs: s.tabs.map((t) => (t.id === id ? { ...t, ...(typeof patch === "function" ? patch(t) : patch) } : t)) }))
}
export function patchView(patch: Partial<View>, id = get().active) {
  if (id != null) patchTab(id, (t) => ({ view: { ...t.view, ...patch } }))
}
/** Makes the other pane of the split view the one in use. */
export function swapPanes() {
  set((s) => {
    const [mine, other] = [s.tabs.find((t) => t.id === s.active), s.split]
    if (!mine || !other) return {}
    return {
      active: other.id,
      split: { id: mine.id, view: mine.view, side: other.side === "left" ? "right" : "left" },
      tabs: s.tabs.map((t) => (t.id === other.id ? { ...t, view: other.view } : t)),
      editing: null,
    }
  })
}
/** Shows a document beside the active one, or stops doing so. */
export function splitWith(id: number | null) {
  set((s) => {
    const t = s.tabs.find((t) => t.id === id)
    // Pages and Compare fill the middle by themselves.
    const right = s.prefs.right === "pages" || s.prefs.right === "compare" ? null : s.prefs.right
    return t ? { split: { id: t.id, view: { ...t.view }, side: s.split?.side ?? "right" }, prefs: { ...s.prefs, right } } : { split: null }
  })
}
export const emptySearch: Search = {
  text: "", match_case: false, whole_word: false, regex: false, hits: [], current: -1, running: false, done: 0,
}
export function makeTab(doc: DocState, sizes: [number, number][], prefs: Prefs, page: number): Tab {
  return {
    id: doc.id,
    doc,
    geometry: sizes.map(roughGeometry),
    exact: false,
    view: { mode: prefs.mode, cover: false, zoom: 1, fit: prefs.fit, turns: 0, page: Math.min(page, doc.page_count - 1) },
    annots: null,
    labels: null,
    fields: null,
    facts: null,
    selection: null,
    selected: [],
    search: emptySearch,
    history: { back: [], forward: [] },
  }
}
