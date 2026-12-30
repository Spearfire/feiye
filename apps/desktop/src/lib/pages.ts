import { toast } from "sonner"
import { selectedPages, useSelectedPages } from "@/tools/page-selection"
import { selectedText } from "@/viewer/api"
import { change, confirm, setPrefs } from "./docs"
import { call } from "./host"
import { activeTab, get, type Tab } from "./store"
import type { OutlineItem } from "./types"
import { plural } from "./utils"

export const PAPERS = { a4: ["A4", 595.28, 841.89], letter: ["Letter", 612, 792], legal: ["Legal", 612, 1008], a3: ["A3", 841.89, 1190.55], a5: ["A5", 419.53, 595.28] } as const

function targetPages(): number[] {
  const t = activeTab()
  if (!t) return []
  const picked = get().prefs.right === "pages" ? selectedPages(t.id) : []
  return picked.length ? picked : [t.view.page]
}
export const rotatePages = (degrees: number, pages = targetPages()) => change("page.rotate", { pages, degrees })
export const duplicatePages = (pages = targetPages()) => change("page.duplicate", { pages })
export async function straightenPages() {
  const t = activeTab()
  if (!t) return
  const picked = get().prefs.right === "pages" ? selectedPages(t.id) : []
  const n = await change<number>("page.straighten", { pages: picked.length ? picked : null })
  if (n === undefined) return
  if (n) toast.success(`${plural(n, "page")} straightened`)
  else toast.info("No crooked pages found")
}
export async function deletePages(pages = targetPages()) {
  const t = activeTab()
  if (!t) return
  if (pages.length >= t.doc.page_count) return void toast.info("A document needs at least one page.")
  await change("page.delete", { pages })
  useSelectedPages.setState({ doc: t.id, pages: [] })
}
export const bookmarkTitle = async (t: Tab, page: number) => (await selectedText()).replace(/\s+/g, " ").trim().slice(0, 120) || `Page ${pageLabel(t, page)}`
export async function addBookmark(page?: number) {
  const t = activeTab()
  if (!t) return
  const at = page ?? t.view.page
  const title = await bookmarkTitle(t, at)
  const items = await call<OutlineItem[]>("outline.get", { doc: t.id }).catch(() => [])
  if ((await change("outline.set", { items: [...items, { title, page: at, children: [] }] })) !== undefined) setPrefs({ left: "outline" })
}
export async function bookmarksFromHeadings() {
  const t = activeTab()
  if (!t) return
  const old = await call<OutlineItem[]>("outline.get", { doc: t.id }).catch(() => [])
  if (old.length && !(await confirm("Replace the Bookmarks?", "The bookmarks of this document make way for new ones. You can undo this.", "Replace"))) return
  const n = await change<number>("outline.from_headings")
  if (n === undefined) return
  setPrefs({ left: "outline" })
  toast.success(`${plural(n, "bookmark")} made`)
}

export const pageLabel = (t: Tab, page: number) => t.labels?.[page] || String(page + 1)
export function findPage(t: Tab, text: string): number | null {
  const q = text.trim().toLowerCase()
  const i = t.labels?.findIndex((l) => l.toLowerCase() === q) ?? -1
  if (i >= 0) return i
  const n = parseInt(q, 10)
  return n >= 1 ? Math.min(n, t.doc.page_count) - 1 : null
}
