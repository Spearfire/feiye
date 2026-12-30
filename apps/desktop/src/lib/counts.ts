import { setPrefs } from "./docs"
import { activeTab, get, set, type Tab } from "./store"
import type { Annot, Color } from "./types"

const SUBJECT = "Count: "
const COLORS: Color[] = ["#dc2626", "#2563eb", "#16a34a", "#ea580c", "#7c3aed", "#0d9488", "#db2777", "#92400e"]

export interface Count {
  name: string
  color: Color
}
export const countOf = (a: Annot) => (a.kind === "circle" && a.subject.startsWith(SUBJECT) ? a.subject.slice(SUBJECT.length) : null)
export const subjectOf = (name: string) => SUBJECT + name

/** Everything that can be counted: what was set up on this PC and what the document already has marks for. */
export function countsIn(tab: Tab | null, own: Count[]): (Count & { ids: string[] })[] {
  const all = new Map(own.map((c) => [c.name, { ...c, ids: [] as string[] }]))
  for (const a of tab?.annots ?? []) {
    const name = countOf(a)
    if (!name) continue
    const group = all.get(name) ?? { name, color: a.color ?? COLORS[0], ids: [] }
    group.ids.push(a.id)
    all.set(name, group)
  }
  return [...all.values()]
}

export function addCount(name: string): Count {
  const known = countsIn(activeTab(), get().prefs.counts)
  const color = COLORS.find((c) => !known.some((k) => k.color === c)) ?? COLORS[known.length % COLORS.length]
  const made = known.find((k) => k.name === name) ?? { name, color }
  if (!get().prefs.counts.some((c) => c.name === name)) setPrefs({ counts: [...get().prefs.counts, { name, color: made.color }] })
  return made
}
/** What the next click counts. */
export function counting(): Count {
  const known = countsIn(activeTab(), get().prefs.counts)
  const now = known.find((c) => c.name === get().counting) ?? known[0] ?? addCount("Items")
  if (get().counting !== now.name) set({ counting: now.name })
  return now
}
