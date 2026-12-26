import { create } from "zustand"
import { runJob } from "@/lib/docs"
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
export interface Comparison {
  a: number
  b: number
  data: { summary: Record<"added" | "removed" | "changed" | "pages_added" | "pages_removed", number>; pages: ComparePage[] }
}
const store = create<{ result: Comparison | null }>(() => ({ result: null }))
export const useCompare = () => store((s) => s.result)
export async function runCompare(a: number, b: number, mode: "text" | "visual") {
  const data = await runJob<Comparison["data"]>("Comparing", "compare.run", { a, b, mode })
  if (data) store.setState({ result: { a, b, data } })
}
