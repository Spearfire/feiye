import { useEffect, useRef, useState } from "react"
import { addAnnots, change } from "@/lib/docs"
import { normRect, type PageTransform } from "@/lib/geometry"
import { get, set, styleFor, type Style, type Tab } from "@/lib/store"
import type { ContentObject, Font } from "@/lib/types"

const cssFont = (f?: Font | null): React.CSSProperties => ({
  fontFamily: { sans: "Arial, Helvetica, sans-serif", serif: "'Times New Roman', Times, serif", mono: "'Courier New', monospace" }[f?.family ?? "sans"],
  fontWeight: f?.bold ? 700 : 400,
  fontStyle: f?.italic ? "italic" : "normal",
})

/** Text entry directly on the page: new text, text boxes and existing page text. */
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
  const area = useRef<HTMLTextAreaElement>(null)
  const done = useRef(false)
  useEffect(() => {
    // The click that opened the editor would otherwise take focus straight back.
    const id = requestAnimationFrame(() => {
      area.current?.focus()
      area.current?.select()
    })
    return () => cancelAnimationFrame(id)
  }, [])

  const px = style.font_size * t.scale
  const box = annot ? t.box(annot.rect) : content ? t.box(content.rect) : null
  const at = editing.at ? t.toScreen(editing.at) : [0, 0]

  const commit = () => store().finally(() => set({ typing: false }))
  const store = async () => {
    if (done.current) return
    done.current = true
    const text = value.replace(/\s+$/, "")
    const el = area.current!
    const [w, h] = [el.scrollWidth + 4, el.scrollHeight]
    set({ editing: null })
    // A text box nobody wrote in is not worth keeping.
    if (annot && !annot.contents && !text) return void (await change("annot.delete", { ids: [annot.id] }))
    if (annot) {
      // The box grows with the text, so nothing is cut off on the page.
      const grown = box && annot.kind !== "callout" && h > box.height + 1 ? { rect: normRect(t.toUser([box.left, box.top]), t.toUser([box.left + box.width, Math.min(box.top + h + 4 * t.scale, t.height)])) } : {}
      if (text !== annot.contents) await change("annot.update", { id: annot.id, patch: { contents: text, ...grown } })
    } else if (content) {
      if (!text) await change("content.delete", { page: editing.page, ids: [content.id] })
      else if (text !== content.text) await change("content.edit_text", { page: editing.page, id: content.id, text })
    } else if (text) {
      if (!get().prefs.sticky && get().tool === tool) set({ tool: "select" })
      const rect = normRect(t.toUser([at[0], at[1]]), t.toUser([Math.min(at[0] + w, t.width), at[1] + h]))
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
        ...cssFont(style.font),
        fontSize: px,
        lineHeight: 1.2,
        color: style.text_color,
        textAlign: style.align,
        fieldSizing: "content",
        minWidth: 24,
        minHeight: px * 1.25,
        ...(box
          ? { left: box.left, top: box.top, minWidth: box.width, minHeight: box.height, ...(annot && { width: box.width, whiteSpace: "pre-wrap" }) }
          : { left: at[0], top: at[1], maxWidth: t.width - at[0] }),
      } as React.CSSProperties}
    />
  )
}
