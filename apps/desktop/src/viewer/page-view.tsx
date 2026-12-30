import { memo, useEffect, useState } from "react"
import type { PageTransform } from "@/lib/geometry"
import { isOpen } from "@/lib/sides"
import { useStore, type Tab, type Tool } from "@/lib/store"
import type { PageText, Rect, SearchHit } from "@/lib/types"
import { cn } from "@/lib/utils"
import { AnnotLayer } from "./annot-layer"
import { ContentLayer } from "./content-layer"
import { FormLayer } from "./form-layer"
import { InlineEditor } from "./inline-editor"
import { LinkLayer } from "./link-layer"
import { PageCanvas } from "./page-canvas"
import { useSpeech } from "./speech"
import { loadText, ordered, rangeRects } from "./text"
import { ToolLayer } from "./tool-layer"

const CROSS: Tool[] = ["hand", "select", "edit-content", "eraser"]
const cursorFor = (tool: Tool) => (tool === "zoom" ? "cursor-zoom-in" : CROSS.includes(tool) ? "" : "cursor-crosshair")

interface Props {
  tab: Tab
  page: number
  t: PageTransform
  x: number
  y: number
  w: number
  h: number
  visible: { left: number; top: number; right: number; bottom: number } | null
  priority: number
  focused: boolean
}

export const PageView = memo(function PageView({ tab, page, t, x, y, w, h, visible, priority, focused }: Props) {
  const text = usePageText(tab.id, tab.doc.revision, page, !!visible)
  const tool = useStore((s) => s.tool)
  const hide = useStore((s) => s.prefs.hide_annots)
  const editing = useStore((s) => s.editing)
  const [shown, setShown] = useState(0)
  const designing = useStore((s) => isOpen("form", s.prefs) && !s.reading)
  return (
    <section
      data-page={page}
      aria-label={`Page ${page + 1}`}
      className={cn("absolute bg-white shadow-[0_0_0_1px_var(--page-edge),0_2px_10px_-2px_var(--page-edge)]", cursorFor(tool))}
      style={{ left: x, top: y, width: w, height: h }}
    >
      <PageCanvas
        doc={tab.id}
        revision={tab.doc.revision}
        page={page}
        turns={tab.view.turns}
        t={t}
        w={w}
        h={h}
        annotations={!hide}
        priority={priority}
        visible={visible}
        onShown={setShown}
      />
      <TextHighlights tab={tab} page={page} t={t} text={text} />
      <ToolLayer tab={tab} page={page} t={t} text={text} focused={focused} shown={shown} />
      {["select", "hand", "link"].includes(tool) && <LinkLayer tab={tab} page={page} t={t} active={!!visible} editing={tool === "link"} />}
      {designing || (!hide && !!tab.fields?.length) ? <FormLayer tab={tab} page={page} t={t} designing={designing} shown={shown} /> : null}
      {!hide && <AnnotLayer tab={tab} page={page} t={t} interactive={tool === "select"} shown={shown} />}
      {tool === "edit-content" && <ContentLayer tab={tab} page={page} t={t} shown={shown} />}
      {focused && editing?.page === page && <InlineEditor tab={tab} t={t} editing={editing} />}
    </section>
  )
})

function usePageText(doc: number, revision: number, page: number, wanted: boolean) {
  const [text, setText] = useState<PageText | null>(null)
  useEffect(() => {
    if (!wanted) return
    let live = true
    void loadText(doc, revision, page).then((t) => live && setText(t))
    return () => {
      live = false
    }
  }, [doc, revision, page, wanted])
  return text
}

const byPage = new WeakMap<SearchHit[], Map<number, { hit: SearchHit; i: number }[]>>()
function hitsOn(hits: SearchHit[], page: number) {
  let pages = byPage.get(hits)
  if (!pages) {
    byPage.set(hits, (pages = new Map()))
    for (const [i, hit] of hits.entries()) {
      const list = pages.get(hit.page)
      if (list) list.push({ hit, i })
      else pages.set(hit.page, [{ hit, i }])
    }
  }
  return pages.get(page) ?? []
}
const TextHighlights = memo(function TextHighlights({ tab, page, t, text }: { tab: Tab; page: number; t: PageTransform; text: PageText | null }) {
  const { hits, current } = tab.search
  const reading = useSpeech((s) => (s.now?.doc === tab.id && s.now.page === page ? s.now.range : null))
  const spoken = reading && text ? rangeRects(text, ...reading) : []
  let selected: Rect[] = []
  if (tab.selection && text) {
    const [a, b] = ordered(tab.selection)
    if (page >= a[0] && page <= b[0]) selected = rangeRects(text, page === a[0] ? a[1] : 0, page === b[0] ? b[1] : text.text.length)
  }
  return (
    <div className="pointer-events-none absolute inset-0 overflow-hidden mix-blend-multiply" data-testid="highlights">
      {hitsOn(hits, page).map(({ hit, i }) =>
        hit.rects.map((r, k) => (
          <div key={`${i}-${k}`} className={cn("absolute rounded-[2px]", i === current ? "bg-orange-400" : "bg-(--hit-mark)")} style={t.box(r)} />
        )),
      )}
      {spoken.map((r, i) => (
        <div key={i} data-testid="spoken" className="absolute bg-(--text-mark)" style={t.box(r)} />
      ))}
      {selected.map((r, i) => (
        <div key={i} data-testid="selection" className="absolute bg-(--text-mark)" style={t.box(r)} />
      ))}
    </div>
  )
})
