import { useEffect, useRef, useState } from "react"
import { addAnnots, change } from "@/lib/docs"
import { cssFont, useTypefaces } from "@/lib/fonts"
import { normRect, type PageTransform } from "@/lib/geometry"
import { get, set, styleFor, type Style, type Tab } from "@/lib/store"
import type { ContentObject, Rect } from "@/lib/types"

const LEADING = 1.2
/** How far the box reaches over to the left of the spot the text is aligned to. */
const BEFORE = { left: 0, center: -50, right: -100 }

export function InlineEditor({ tab, t, editing }: { tab: Tab; t: PageTransform; editing: NonNullable<ReturnType<typeof get>["editing"]> }) {
  const annot = editing.annot ? tab.annots?.find((a) => a.id === editing.annot) : undefined
  const content = editing.content ? (JSON.parse(editing.content) as ContentObject) : undefined
  const tool = get().tool === "add-text" ? "add-text" : "typewriter"
  const style: Style = annot
    ? { ...styleFor(get().prefs, annot.kind), ...(annot.font && { font: annot.font }), ...(annot.font_size && { font_size: annot.font_size }), text_color: annot.text_color ?? "#111827", align: annot.align ?? "left" }
    : content
      ? { ...styleFor(get().prefs, tool), ...(content.font && { font: content.font }), font_size: content.size ?? 12, text_color: content.color ?? "#000000" }
      : styleFor(get().prefs, tool)
  const [value, setValue] = useState(annot?.contents ?? content?.text ?? "")
  const typefaces = useTypefaces()
  const area = useRef<HTMLTextAreaElement>(null)
  const done = useRef(false)
  useEffect(() => {
    const id = requestAnimationFrame(() => {
      area.current?.focus()
      area.current?.select()
    })
    return () => cancelAnimationFrame(id)
  }, [])

  const px = style.font_size * t.scale
  const box = annot ? t.box(annot.rect) : content ? t.box(content.rect) : null
  const at = editing.at ? t.toScreen(editing.at) : [0, 0]
  const typed = annot?.kind === "typewriter"
  // The engine makes the box of typed text as wide as its lines, unless somebody drew it narrower.
  const unbroken = typed && box && box.height / px < (annot.contents.split("\n").length + 0.7) * LEADING
  const side = { left: 0, center: 0.5, right: 1 }[style.align]

  const commit = () => store().finally(() => set({ typing: false }))
  const store = async () => {
    if (done.current) return
    done.current = true
    const text = value.replace(/\s+$/, "")
    const el = area.current!
    const h = el.scrollHeight
    set({ editing: null })
    if (annot && !annot.contents && !text) return void (await change("annot.delete", { ids: [annot.id] }))
    if (annot) {
      const grown = box && !typed && annot.kind !== "callout" && h > box.height + 1 ? { rect: normRect(t.toUser([box.left, box.top]), t.toUser([box.left + box.width, Math.min(box.top + h + 4 * t.scale, t.height)])) } : {}
      if (text !== annot.contents) await change("annot.update", { id: annot.id, patch: { contents: text, ...grown } })
    } else if (content) {
      if (!text) await change("content.delete", { page: editing.page, ids: [content.id] })
      else if (text !== content.text) await change("content.edit_text", { page: editing.page, id: content.id, text })
    } else if (text) {
      if (!get().prefs.sticky && get().tool === tool) set({ tool: "select" })
      const [x, y] = editing.at!
      const rect: Rect = [x, y, x, y]
      const common = { font: style.font, align: style.align }
      if (tool === "add-text") await change("content.add_text", { page: editing.page, rect, text, size: style.font_size, color: style.text_color, ...common })
      else await addAnnots([{ page: editing.page, kind: "typewriter", rect, contents: text, font_size: style.font_size, text_color: style.text_color, width: 0, color: null, ...common }], true)
    }
  }
  return (
    <textarea
      ref={area}
      dir="auto"
      data-interactive
      data-testid="inline-editor"
      aria-label="Text"
      value={value}
      spellCheck
      onChange={(e) => {
        set({ typing: true })
        setValue(content ? e.target.value.replace(/\n/g, " ") : e.target.value)
      }}
      onBlur={() => void commit()}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (e.key === "Escape") void commit()
        if (e.key === "Enter" && (e.ctrlKey || content)) {
          e.preventDefault()
          void commit()
        }
      }}
      className="ring-marker absolute z-20 resize-none overflow-hidden rounded-[2px] bg-white/95 p-0 whitespace-pre outline-none ring-2"
      style={{
        ...cssFont(typefaces, style.font),
        fontSize: px,
        lineHeight: LEADING,
        color: style.text_color,
        textAlign: style.align,
        fieldSizing: "content",
        minWidth: 24,
        minHeight: px * 1.25,
        ...(box
          ? { left: box.left + (unbroken ? box.width * side : 0), top: box.top, minWidth: box.width, minHeight: box.height, ...(annot && !unbroken && { width: box.width, whiteSpace: "pre-wrap" }) }
          : { left: at[0], top: at[1], maxWidth: side === 0.5 ? 2 * Math.min(at[0], t.width - at[0]) : side ? at[0] : t.width - at[0] }),
        ...(side && (!box || unbroken) && { transform: `translateX(${BEFORE[style.align]}%)` }),
      } as React.CSSProperties}
    />
  )
}
