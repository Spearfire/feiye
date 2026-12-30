import { setPrefs } from "./docs"
import { defaultPrefs, get, set, VIEWS, type Panel, type Prefs, type Side, type ViewPanel } from "./store"

/** These two take the place of the page, so only one of them is open. */
const WIDE: (Panel | null)[] = ["pages", "compare"]
const across = (side: Side): Side => (side === "left" ? "right" : "left")
const isView = (p: Panel | null) => VIEWS.includes(p as ViewPanel)

export const actionOf = (p: Panel) => (p === "thumbnails" ? "panel.pages" : `${isView(p) ? "panel" : "open"}.${p}`)
export const isOpen = (p: Panel, { left, right }: Prefs = get().prefs) => left === p || right === p
/** A panel opens beside its icon. */
const sideOf = (p: Panel): Side => (get().prefs.sides.left.includes(p) ? "left" : "right")
export const shownIcons = ({ sides, hidden_tools }: Prefs, side: Side) => sides[side].filter((p) => !hidden_tools.includes(p))

function put(side: Side, p: Panel | null) {
  const other = across(side)
  setPrefs({ [side]: p, ...(WIDE.includes(p) && WIDE.includes(get().prefs[other]) && { [other]: null }) })
}
export const showPanel = (p: Panel) => put(sideOf(p), p)
export function togglePanel(p: Panel) {
  const side = sideOf(p)
  const was = get().prefs[side]
  const now = was === p ? null : p
  put(side, now)
  if ([was, now].some((x) => x && !isView(x))) set({ tool: "select", pending: null, editing: null, ...(WIDE.includes(now) && { split: null }) })
}
export function showHistory(wanted: Side) {
  const { prefs } = get()
  const side = prefs.sides[wanted].length ? wanted : across(wanted)
  setPrefs({ history: true, history_side: side, [side]: prefs[side] ?? shownIcons(prefs, side)[0] ?? prefs.sides[side][0] })
}

/** Puts an icon in front of another one, or last. A panel that is open goes along. */
export function moveIcon(p: Panel, to: Side, before?: Panel) {
  const { prefs } = get()
  const from = sideOf(p)
  const sides = { left: prefs.sides.left.filter((x) => x !== p), right: prefs.sides.right.filter((x) => x !== p) }
  sides[to].splice(before ? sides[to].indexOf(before) : sides[to].length, 0, p)
  setPrefs({ sides, ...(from !== to && prefs[from] === p && { [from]: null, [to]: p }) })
}
export function resetIcons() {
  const { left, right } = get().prefs
  const { sides } = defaultPrefs
  const home = (side: Side) => [left, right].find((p) => p && sides[side].includes(p)) ?? null
  setPrefs({ sides, left: home("left"), right: home("right") })
}
