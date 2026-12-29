import { nudgeItems } from "./clipboard"
import { actions, byId, leaveReading, runAction, type Action } from "./actions"
import { activeTab, get, patchTab, set, useStore, type Prefs } from "./store"
import { turnPage, viewer } from "@/viewer/api"

/** Keys that move through a page, a text or a window whatever else is set up. */
const FIXED = /^((Shift\+)?(Escape|Enter|Space|Tab|Arrow\w+|PageUp|PageDown)|Alt\+(F4|Tab|Space))$/
/** A single character, which picks something only while nothing is being typed. */
const PLAIN = /^(Shift\+)?.$/
/** What belongs to a text field while one is being typed in. */
const TYPING = /^((Shift\+)?.|Ctrl\+(C|A|Z|Y|X|V|B)|Ctrl\+Shift\+Z|(Ctrl\+)?(Shift\+)?(Delete|Backspace|Insert|Home|End|Arrow\w+))$/

/** The keys of a press as they are written, or null while only Ctrl, Alt or Shift is down. */
export function chord(e: KeyboardEvent) {
  if (/^(Control|Shift|Alt|AltGraph|Meta|CapsLock|NumLock|Dead|Process|Unidentified)$/.test(e.key) || e.getModifierState("AltGraph")) return null
  const parts = []
  if (e.ctrlKey || e.metaKey) parts.push("Ctrl")
  if (e.altKey) parts.push("Alt")
  let key = e.key === " " ? "Space" : e.key.length === 1 ? e.key.toUpperCase() : e.key
  if (e.code === "Equal" && e.shiftKey) key = "="
  if (e.code === "Minus") key = "-"
  if (e.shiftKey && /^Digit\d$/.test(e.code)) key = e.code[5]
  if (e.shiftKey && key !== "+") parts.push("Shift")
  return [...parts, key].join("+")
}
export const isFixed = (c: string) => FIXED.test(c)
export const isPlain = (c: string) => PLAIN.test(c)
export const written = (c: string) => c.replace("Arrow", "").replace("PageDown", "PgDn").replace("PageUp", "PgUp")

type Own = Prefs["shortcuts"]
export const keysOf = (id: string, own: Own = get().prefs.shortcuts): string[] => own[id] ?? byId[id]?.keys ?? []
/** The shortcut shown beside a command. */
export const firstKey = (id: string, own?: Own) => {
  const c = keysOf(id, own)[0]
  return c && written(c)
}
export const useKey = (id: string) => useStore((s) => firstKey(id, s.prefs.shortcuts))
/** The other commands that have one of these keys. */
export const clashes = (id: string, keys: string[], own?: Own) =>
  actions.filter((a) => a.id !== id).flatMap((a) => keysOf(a.id, own).filter((c) => keys.includes(c)).map((c) => [c, a] as const))
/** `own` with these keys for a command, taken away from every other one. */
export function assign(own: Own, id: string, keys: string[]): Own {
  const next = { ...own, [id]: keys }
  for (const [c, a] of clashes(id, keys, own)) next[a.id] = keysOf(a.id, next).filter((k) => k !== c)
  return Object.fromEntries(Object.entries(next).filter(([id, keys]) => keys.join() !== (byId[id]?.keys ?? []).join()))
}

let from: Own | undefined
let map = new Map<string, Action>()
function keymap() {
  const own = get().prefs.shortcuts
  if (own !== from) {
    from = own
    map = new Map([...actions].sort((a, b) => +(a.id in own) - +(b.id in own)).flatMap((a) => keysOf(a.id, own).map((c) => [c, a] as const)))
  }
  return map
}

export function installShortcuts() {
  addEventListener("keydown", (e) => {
    const el = e.target as HTMLElement
    const typing = el.matches("input, textarea, select, [contenteditable]")
    const c = chord(e) ?? ""
    if (/^(Ctrl\+([RPFGSONDHLJUBMEK0=+-]|F5)|Ctrl\+Shift\+[RIDPGSFN=+-]|(Shift\+)?F5|F3|F7)$/.test(c)) e.preventDefault()
    // What Escape has just closed is no longer on the page.
    if (get().dialog || get().ask || !el.isConnected || el.closest("[role=menu], [role=dialog], [role=listbox]:not([data-shortcuts])")) return
    if (e.key === "Escape") {
      const s = get()
      if (s.tool !== "select" || s.pending) set({ tool: "select", pending: null })
      else if (s.reading || s.fullscreen) void leaveReading()
      const t = activeTab()
      if (t) patchTab(t.id, { selected: [], selection: null })
      return
    }
    const a = typing && TYPING.test(c) ? undefined : keymap().get(c)
    if (a && !PLAIN.test(c)) {
      e.preventDefault()
      return runAction(a.id)
    }
    if (typing) return
    const step = e.shiftKey ? 10 : 1
    const nudge = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key]
    if (nudge && !e.ctrlKey && !e.altKey && !el.closest("[data-panel], [data-bar]") && nudgeItems(nudge[0], nudge[1])) return e.preventDefault()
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
      if (a && get().prefs.single_keys) runAction(a.id)
    }
  })
  addEventListener("contextmenu", (e) => {
    if (!(e.target as Element).closest("input, textarea, [data-context]")) e.preventDefault()
  })
}
