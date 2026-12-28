/** Wire types. See docs/COMMANDS.md. */
export type Point = [number, number]
export type Rect = [number, number, number, number]
export type Quad = [Point, Point, Point, Point]
export type Color = string

export interface DocState {
  id: number
  name: string
  path: string | null
  revision: number
  page_count: number
  dirty: boolean
  undo: string | null
  redo: string | null
  security: null | Record<"owner" | "print" | "modify" | "copy" | "annotate" | "fill_forms" | "assemble", boolean>
}
export interface Geometry {
  crop: Rect
  rotate: number
  width: number
  height: number
  /** Real points per unit of all of these. Only very large sheets differ from 1. */
  unit: number
}
export interface SearchOptions {
  match_case: boolean
  whole_word: boolean
  regex: boolean
}
export interface RecentFile {
  path: string
  name: string
  page: number
  opened: number
  pinned: boolean
}
export interface PageText {
  text: string[]
  boxes: number[]
}
export interface SearchHit {
  page: number
  start: number
  end: number
  rects: Rect[]
  before: string
  text: string
  after: string
}
export interface Font {
  family: "sans" | "serif" | "mono"
  bold: boolean
  italic: boolean
}
export type Align = "left" | "center" | "right"

export type AnnotKind =
  | "note" | "highlight" | "underline" | "squiggly" | "strikeout" | "caret" | "replace" | "textbox" | "callout"
  | "typewriter" | "ink" | "line" | "arrow" | "square" | "circle" | "polygon" | "polyline" | "cloud" | "stamp"
  | "file" | "redact" | "distance" | "perimeter" | "area" | "angle" | "other"
export type LineEnd =
  | "none" | "open_arrow" | "closed_arrow" | "open_arrow_reversed" | "closed_arrow_reversed" | "circle" | "square"
  | "diamond" | "butt" | "slash"
export interface Measure {
  scale: number
  unit: string
  precision: number
  label?: string
}
export interface Annot {
  id: string
  page: number
  kind: AnnotKind
  rect: Rect
  quads?: Quad[] | null
  points?: Point[] | null
  strokes?: Point[][] | null
  color: Color | null
  fill: Color | null
  text_color: Color | null
  opacity: number
  width: number
  dash: "solid" | "dashed" | "dotted"
  line_ends?: [LineEnd, LineEnd] | null
  font?: Font | null
  font_size?: number | null
  align?: Align | null
  rotation?: number | null
  contents: string
  author: string
  subject: string
  created: string | null
  modified: string | null
  reply_to?: string | null
  status?: string | null
  locked: boolean
  hidden: boolean
  printable: boolean
  icon?: string | null
  stamp?: string | null
  file_name?: string | null
  measure?: Measure | null
  editable: boolean
}
export type NewAnnot = Partial<Annot> & {
  page: number
  kind: AnnotKind
  image_path?: string
  image_data?: string
  file_path?: string
}

type FieldKind = "text" | "checkbox" | "radio" | "combo" | "list" | "button" | "signature"
export interface Field {
  id: string
  name: string
  label: string
  kind: FieldKind
  page: number
  rect: Rect
  value: string | string[] | null
  on_value?: string | null
  options: { value: string; label: string }[]
  read_only: boolean
  required: boolean
  multiline: boolean
  password: boolean
  comb: boolean
  max_len?: number | null
  editable: boolean
  multi_select: boolean
  font_size: number
  align: Align
  text_color: Color | null
  border_color: Color | null
  fill_color: Color | null
  border_width: number
  format?: { type: string; [k: string]: unknown } | null
  range?: [number | null, number | null] | null
  calculate?: { op: string; fields: string[] } | { expr: string } | null
  has_custom_script: boolean
  signed: boolean
  tab_index: number
}

export interface OutlineItem {
  /** Sent back unchanged so the engine keeps details it does not expose. */
  id?: string
  title: string
  page?: number | null
  y?: number | null
  url?: string | null
  bold?: boolean
  italic?: boolean
  color?: Color | null
  open?: boolean
  children: OutlineItem[]
}
export type LinkTarget =
  | { page: number; y?: number | null }
  | { url: string }
  | { file: string }
  | { action: string }
  | { blocked: string }
export interface Link {
  id: string
  rect: Rect
  target: LinkTarget
}
export interface Attachment {
  id: string
  name: string
  description: string
  size: number
  modified: string | null
}
export interface Layer {
  id: string
  name: string
  visible: boolean
  locked: boolean
  group?: string | null
}
export interface ContentObject {
  id: string
  kind: "text" | "image" | "path"
  rect: Rect
  text?: string | null
  font?: Font | null
  size?: number | null
  color?: Color | null
  editable: boolean
  reason?: string | null
}
export interface Identity {
  id: string
  name: string
  issuer: string
  email: string | null
  expires: string
  source: "file" | "windows"
  path?: string | null
  expired: boolean
}
export interface Signature {
  field: string
  page?: number | null
  rect?: Rect | null
  signer: string
  issuer: string
  email: string | null
  time: string | null
  time_source: "timestamp" | "claimed"
  reason: string | null
  location: string | null
  certified?: 1 | 2 | 3 | null
  status: "valid" | "unknown" | "invalid"
  trust: "trusted" | "self_signed" | "untrusted" | "expired" | "revoked"
  covers_whole_file: boolean
  changes: string[]
  message: string
  algorithm: string
  chain: { subject: string; issuer: string; from: string; to: string }[]
}
export interface Printer {
  id: string
  name: string
  default: boolean
  status: string
  location: string
}
export interface PrinterCaps {
  papers: { id: number | string; name: string; width: number; height: number; margins: Rect }[]
  bins: { id: number | string; name: string }[]
  duplex: boolean
  color: boolean
  collate: boolean
  max_copies: number
  dpis: number[]
  default_paper: number | string | null
  default_dpi: number | null
}
export interface PrintLayout {
  sheets: number
  sides: number
  paper: { width: number; height: number }
  margins: Rect
  scale?: number | null
  sheet_pages: number[][]
}
