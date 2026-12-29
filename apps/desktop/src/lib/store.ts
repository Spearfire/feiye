import { create } from "zustand"
import { roughGeometry } from "./geometry"
import type { Update } from "./host"
import type { PasswordStyle } from "./passwords"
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
  cover: boolean
  zoom: number
  fit: Fit
  turns: number
  page: number
}
export interface Selection {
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
  hidden: boolean
}
export interface Tab {
  id: number
  doc: DocState
  geometry: Geometry[]
  exact: boolean
  view: View
  annots: Annot[] | null
  labels: string[] | null
  fields: Field[] | null
  facts: Facts | null
  selection: Selection | null
  selected: string[]
  search: Search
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
  asked_default: boolean
  update_check: boolean
  lockdown: boolean
  highlight_fields: boolean
  single_keys: boolean
  shortcuts: Record<string, string[]>
  units: "mm" | "in" | "pt"
  styles: Partial<Record<string, Partial<Style>>>
  measure: { scale: number; unit: string; precision: number }
  snap: boolean
  snap_fill: boolean
  fill_across: Align
  fill_down: "center" | "line"
  date_format: string
  center_signature: boolean
  password: PasswordStyle
  hide_annots: boolean
  sticky: boolean
  stamps_at_cursor: boolean
  drag_pages: boolean
  colors: Colors
  palette: boolean
  theme_button: boolean
  status_bar: boolean
  selection_bar: boolean
  history: boolean
  history_side: "left" | "right"
  history_folded: boolean
  hidden_tools: RightPanel[]
  timestamp_server: string
  comments: "written" | "all"
}
export interface Colors {
  text: Color
  frame: Color
  fields: Color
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
  asked_default: false,
  update_check: true,
  lockdown: false,
  highlight_fields: true,
  single_keys: true,
  shortcuts: {},
  units: "mm",
  styles: {},
  measure: { scale: 25.4 / 72, unit: "mm", precision: 1 },
  snap: true,
  snap_fill: true,
  fill_across: "left",
  fill_down: "center",
  date_format: "system",
  center_signature: true,
  password: { length: 20, upper: true, lower: true, numbers: true, symbols: true, clear: true },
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
  font: { family: "Inter", bold: false, italic: false },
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
/** Text that is typed or filled in anywhere lines up the same way. */
export const FILLS_IN = ["typewriter", "add-text", "date"]
export const styleFor = (prefs: Prefs, tool: string): Style => ({ ...base, ...toolDefaults[tool], ...prefs.styles[tool], ...(FILLS_IN.includes(tool) && { align: prefs.fill_across }) })

interface JobInfo {
  id: string
  doc?: number
  label: string
  done: number
  total: number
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

export type AskState =
  | { kind: "password"; path: string; wrong: boolean; resolve: (pw: string | null) => void }
  | { kind: "unsaved"; names: string[]; resolve: (r: "save" | "discard" | "cancel") => void }
  | { kind: "confirm"; title: string; body: string; action: string; danger?: boolean; resolve: (ok: boolean) => void }
  | { kind: "redactions"; name: string; count: number; resolve: (r: "apply" | "keep" | "cancel") => void }
  | { kind: "recover"; names: string[]; resolve: (ok: boolean) => void }

interface State {
  tabs: Tab[]
  active: number | null
  split: { id: number; view: View; side: "left" | "right" } | null
  tool: Tool
  prefs: Prefs
  recent: RecentFile[]
  dialog: DialogState
  ask: AskState | null
  typing: boolean
  date: Date | null
  clip: { doc: number; ids: string[]; at: string; times: number } | null
  jobs: JobInfo[]
  reading: boolean
  fullscreen: boolean
  pending: { image_path?: string; image_data?: string; stamp?: string; aspect?: number } | null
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
  date: null,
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
export function splitWith(id: number | null) {
  set((s) => {
    const t = s.tabs.find((t) => t.id === id)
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
