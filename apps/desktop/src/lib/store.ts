import { create } from "zustand"
import { roughGeometry } from "./geometry"
import type { Update } from "./host"
import type { Count } from "./counts"
import type { Details } from "./details"
import type { PasswordStyle } from "./passwords"
import type {
  Align, Annot, AnnotKind, Color, DocState, Field, Font, Geometry, LineEnd, Point, RecentFile, SearchHit, SearchOptions,
} from "./types"
import type { Recipe } from "@/dialogs/batch-dialog"

/** What shows the document, and what works on it. The two are in this order until somebody moves an icon. */
export const VIEWS = ["thumbnails", "outline", "search", "comments", "attachments", "layers", "signatures"] as const
export const TOOLS = ["comment", "sign", "edit", "pages", "form", "redact", "measure", "protect", "export", "compare"] as const
export type ViewPanel = (typeof VIEWS)[number]
export type ToolPanel = (typeof TOOLS)[number]
export type Panel = ViewPanel | ToolPanel
export type Side = "left" | "right"
export type PageMode = "single" | "continuous" | "double" | "double-continuous"
export type Fit = "width" | "page" | "none"
export type Tool =
  | "select" | "hand" | "snapshot" | "zoom" | "eraser" | "link" | "add-text" | "add-image" | "edit-content" | "crop"
  | "blur" | "pixelate" | "blackout" | "whiteout" | "signature-field" | "calibrate" | "check" | "cross" | "dot" | "signature" | "initials" | "date" | "detail" | "count"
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
  left: Panel | null
  right: Panel | null
  sides: Record<Side, Panel[]>
  restore: boolean
  asked_default: boolean
  update_check: boolean
  lockdown: boolean
  private: boolean
  hide_screen: boolean
  highlight_fields: boolean
  single_keys: boolean
  shortcuts: Record<string, string[]>
  units: "mm" | "in" | "pt"
  styles: Partial<Record<string, Partial<Style>>>
  measure: { scale: number; unit: string; precision: number }
  snap: boolean
  counts: Count[]
  voice: string
  voice_speed: number
  snap_fill: boolean
  fill_across: Align
  fill_down: "center" | "line" | "custom"
  /** 0 puts text on the bottom of its box, 1 at the top. */
  fill_height: number
  date_format: string
  center_signature: boolean
  details: Details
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
  history_side: Side
  history_folded: boolean
  hidden_tools: Panel[]
  timestamp_server: string
  comments: "written" | "all"
  redact_code: Code
  recipes: Recipe[]
  /** The settings that an organization has fixed. */
  managed: (keyof Prefs)[]
}
/** What is written on the box that a redaction leaves. */
export interface Code {
  set: "none" | "foia" | "privacy" | "own"
  text: string
}
/** What a search for things to redact looks for. */
export interface Wanted {
  patterns: string[]
  words: string
  how: SearchOptions
}
export interface Colors {
  text: Color
  frame: Color
  fields: Color
  hits: Color
}
export const defaultColors: Colors = { text: "#a7d8cd", frame: "#155dfc", fields: "#8fc7ff", hits: "#fff085" }
export const defaultPrefs: Prefs = {
  managed: [],
  theme: "system",
  paper: "normal",
  author: "",
  mode: "continuous",
  fit: "width",
  left: "thumbnails",
  right: null,
  sides: { left: [...VIEWS], right: [...TOOLS] },
  restore: true,
  asked_default: false,
  update_check: true,
  lockdown: false,
  private: false,
  hide_screen: false,
  highlight_fields: true,
  single_keys: true,
  shortcuts: {},
  units: "mm",
  styles: {},
  measure: { scale: 25.4 / 72, unit: "mm", precision: 1 },
  snap: true,
  counts: [],
  voice: "",
  voice_speed: 1,
  snap_fill: true,
  fill_across: "left",
  fill_down: "center",
  fill_height: 0.35,
  date_format: "system",
  center_signature: true,
  details: {},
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
  redact_code: { set: "none", text: "" },
  recipes: [],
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
export const FILLS_IN = ["typewriter", "add-text", "date", "detail"]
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
  | { kind: "print" | "settings" | "shortcuts" | "about" | "properties" | "palette" | "goto" | "folder" | "collect" | "details" | "contents" | "scan" | "lock" | "share" | "preserve" | "protect" | "timestamp" | "sanitize" | "optimize" | "inks" | "merge" | "ocr" | "sign-pad" | "insert" | "labels" | "crop" | "resize" | "replace" | "zoom" }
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
  | { kind: "password"; path: string; note?: string; wrong: boolean; resolve: (pw: string | null) => void }
  | { kind: "unsaved"; names: string[]; resolve: (r: "save" | "discard" | "cancel") => void }
  | { kind: "confirm"; title: string; body: string; action: string; danger?: boolean; resolve: (ok: boolean) => void }
  | { kind: "redactions"; name: string; count: number; resolve: (r: "apply" | "keep" | "cancel") => void }
  | { kind: "recover"; names: string[]; resolve: (ok: boolean) => void }

interface State {
  tabs: Tab[]
  active: number | null
  split: { id: number; view: View; side: Side } | null
  tool: Tool
  prefs: Prefs
  recent: RecentFile[]
  dialog: DialogState
  ask: AskState | null
  typing: boolean
  date: Date | null
  /** The saved detail that is placed with the next click. */
  detail: string
  counting: string
  replacing: boolean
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
  detail: "",
  counting: "",
  replacing: false,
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
    const beside = (p: Panel | null) => (p === "pages" || p === "compare" ? null : p)
    return t ? { split: { id: t.id, view: { ...t.view }, side: s.split?.side ?? "right" }, prefs: { ...s.prefs, left: beside(s.prefs.left), right: beside(s.prefs.right) } } : { split: null }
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
