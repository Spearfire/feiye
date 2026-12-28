import { create } from "zustand"
import { runJob } from "@/lib/docs"
import { tabById, useStore, type Tab } from "@/lib/store"
import type { Rect } from "@/lib/types"

export interface Change {
  kind: "added" | "removed" | "changed"
  a_rects: Rect[]
  b_rects: Rect[]
  a_text?: string | null
  b_text?: string | null
}
export interface ComparePage {
  a?: number | null
  b?: number | null
  changes: Change[]
}
/** One stop on the way through the differences: a change, or a page that only one version has. */
export interface Difference {
  pair: number
  kind: Change["kind"]
  change: Change | null
}
type CompareBy = "text" | "visual"
interface Comparison {
  /** The older version. */
  a: number
  b: number
  revisions: [number, number]
  pages: ComparePage[]
  list: Difference[]
}
interface State {
  by: CompareBy
  /** Leave out pages that are the same in both. */
  only: boolean
  result: Comparison | null
  current: number
}
export const useCompare = create<State>(() => ({ by: "text", only: false, result: null, current: 0 }))
export const TINT = { added: "#16a34a", removed: "#dc2626", changed: "#d97706" }

const differences = (pages: ComparePage[]) =>
  pages.flatMap((p, pair): Difference[] => {
    if (p.a == null) return [{ pair, kind: "added", change: null }]
    if (p.b == null) return [{ pair, kind: "removed", change: null }]
    return p.changes.map((change) => ({ pair, kind: change.kind, change }))
  })

/** The comparison a document takes part in, while both versions are open. */
export function useComparison(tab: Tab | null) {
  const result = useCompare((s) => s.result)
  const a = useStore((s) => s.tabs.find((t) => t.id === result?.a))
  const b = useStore((s) => s.tabs.find((t) => t.id === result?.b))
  return result && a && b && (tab === a || tab === b) ? { result, a, b } : null
}

export async function runCompare(a: number, b: number, by = useCompare.getState().by) {
  const revisions = [a, b].map((id) => tabById(id)?.doc.revision ?? 0) as [number, number]
  const data = await runJob<{ pages: ComparePage[] }>("Comparing", "compare.run", { a, b, mode: by })
  if (data) useCompare.setState({ by, current: 0, result: { a, b, revisions, pages: data.pages, list: differences(data.pages) } })
}
export const goToDifference = (current: number) => useCompare.setState({ current })
