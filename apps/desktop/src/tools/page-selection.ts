import { create } from "zustand"
import { activeTab } from "@/lib/store"
export const useSelectedPages = create<{ doc: number | null; pages: number[] }>(() => ({ doc: null, pages: [] }))
export function selectAllPages() {
  const t = activeTab()
  if (t) useSelectedPages.setState({ doc: t.id, pages: Array.from({ length: t.doc.page_count }, (_, i) => i) })
}
export const selectedPages = (doc: number) => (useSelectedPages.getState().doc === doc ? useSelectedPages.getState().pages : [])
