import { create } from "zustand"
import { runJob } from "./docs"
import { showPanel } from "./sides"
import { activeTab } from "./store"
import type { Rect } from "./types"

export interface Suspect {
  page: number | null
  start: number
  end: number
  rects: Rect[]
  why: "invisible" | "same_color" | "covered" | "tiny" | "outside" | "different" | "link" | "instruction"
  text: string
  shows: string | null
  instruction: boolean
}
interface Checked {
  doc: number
  revision: number
  suspects: Suspect[]
  compared: boolean
}
export const useHidden = create<{ checked: Checked | null }>(() => ({ checked: null }))

export async function checkHidden() {
  const t = activeTab()
  if (!t) return
  showPanel("protect")
  const { id, doc: { revision } } = t
  const found = await runJob<Omit<Checked, "doc" | "revision">>("Looking for Hidden Text", "hidden.find", { doc: id })
  if (found) useHidden.setState({ checked: { doc: id, revision, ...found } })
}
