import { memo, useEffect, useRef, useState } from "react"
import { change, setPrefs } from "@/lib/docs"
import { normRect, type PageTransform } from "@/lib/geometry"
import { patchTab, set, tabById, useStore, type Tab } from "@/lib/store"
import type { Field, Point } from "@/lib/types"
import { cn } from "@/lib/utils"
import { endEditing } from "./api"
import { Lifted, useHold } from "./lifted"
import { useEscape } from "./use-escape"

/** Live form controls over the page. The page itself shows committed values. */
export const FormLayer = memo(function FormLayer({ tab, page, t, designing, shown }: { tab: Tab; page: number; t: PageTransform; designing: boolean; shown: number }) {
  const tool = useStore((s) => s.tool)
  const tint = useStore((s) => s.prefs.highlight_fields)
  const fields = tab.fields?.filter((f) => f.page === page) ?? []
  return (
    // With a drawing tool they stay in sight and out of the way.
    <div className="contents" inert={!["select", "hand"].includes(tool)}>
      {fields.map((f) => (designing ? <Designer key={f.id} tab={tab} f={f} t={t} shown={shown} /> : <Control key={f.id} f={f} t={t} tint={tint} page={page} />))}
    </div>
  )
})

const setValue = (f: Field, value: Field["value"]) => change("form.set", { name: f.name, value })
/** Arrow keys choose the next button of a group, as everywhere else. */
function stepRadio(e: React.KeyboardEvent<HTMLElement>) {
  const dir = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key]
  if (!dir) return
  e.preventDefault()
  const group = [...e.currentTarget.closest("[data-testid=viewer]")!.querySelectorAll<HTMLElement>(`[role=radio][data-field="${CSS.escape(e.currentTarget.dataset.field!)}"]`)]
  const next = group[(group.indexOf(e.currentTarget) + dir + group.length) % group.length]
  next.focus()
  next.click()
}

function Control({ f, t, tint, page }: { f: Field; t: PageTransform; tint: boolean; page: number }) {
  const box = t.box(f.rect)
  const name = f.label || f.name
  // A second click may come before the answer to the first.
  const wanted = useRef(f.value)
  useEffect(() => void (wanted.current = f.value), [f.value])
  const toggle = () => {
    wanted.current = wanted.current === f.on_value ? null : f.on_value!
    void setValue(f, wanted.current)
  }
  const common = {
    "data-interactive": true,
    "data-field": f.name,
    "aria-label": name,
    title: f.has_custom_script ? `${name}\nThis field has a custom script, which is not run.` : name,
    "aria-required": f.required || undefined,
    className: cn(
      "absolute rounded-[1px] outline-none focus-visible:ring-2 focus-visible:ring-marker",
      tint && !f.read_only && "bg-field/25",
      f.required && !f.value?.length && "ring-destructive/70 ring-1",
    ),
    style: box as React.CSSProperties,
  }
  if (f.read_only && f.kind !== "signature") return null
  switch (f.kind) {
    case "checkbox":
      return <button {...common} role="checkbox" aria-checked={f.value === f.on_value} onClick={toggle} />
    case "radio":
      return <button {...common} role="radio" aria-checked={f.value === f.on_value} onClick={() => void setValue(f, f.on_value!)} onKeyDown={stepRadio} />
    case "signature":
      return f.signed ? (
        <button {...common} className="absolute" onClick={() => setPrefs({ left: "signatures" })} />
      ) : (
        <button {...common} className={cn(common.className, "text-marker border-marker/60 border border-dashed text-xs font-medium")}
          onClick={() => set({ dialog: { kind: "sign", field: f.name, page, rect: f.rect } })}>
          {box.height > 14 && "Sign Here"}
        </button>
      )
    case "button":
      return null
    case "list":
      return (
        <select {...common} multiple={f.multi_select} size={Math.max(2, f.options.length)}
          className={cn(common.className, "opacity-0 focus:bg-white focus:text-black focus:opacity-100")}
          style={{ ...box, fontSize: (f.font_size || 11) * t.scale }}
          value={(f.multi_select ? [f.value ?? []].flat() : ([f.value].flat()[0] ?? "")) as any}
          onChange={(e) => {
            const v = [...e.target.selectedOptions].map((o) => o.value)
            void setValue(f, f.multi_select ? v : (v[0] ?? null))
          }}>
          {f.options.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
        </select>
      )
    case "combo":
      if (!f.editable)
        return (
          <select {...common} className={cn(common.className, "cursor-pointer appearance-none text-transparent focus:text-black [&>option]:text-black")}
            style={{ ...box, fontSize: Math.min((f.font_size || 11) * t.scale, box.height * 0.7) }}
            value={typeof f.value === "string" ? f.value : ""} onChange={(e) => void setValue(f, e.target.value)}>
            {!f.options.some((o) => o.value === f.value) && <option value={typeof f.value === "string" ? f.value : ""} />}
            {f.options.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
          </select>
        )
      return <TextControl f={f} t={t} common={common} box={box} />
    default:
      return <TextControl f={f} t={t} common={common} box={box} />
  }
}

function TextControl({ f, t, common, box }: { f: Field; t: PageTransform; common: any; box: { height: number } }) {
  const committed = typeof f.value === "string" ? f.value : ""
  const [value, setLocal] = useState(committed)
  const [focused, setFocused] = useState(false)
  useEffect(() => setLocal(committed), [committed])
  const size = f.font_size ? f.font_size * t.scale : f.multiline ? 11 * t.scale : Math.min(12 * t.scale, box.height * 0.68)
  const commit = async () => {
    setFocused(false)
    if (value !== committed && (await setValue(f, value || null)) === undefined) setLocal(committed)
    set({ typing: false })
  }
  const props = {
    ...common,
    value,
    maxLength: f.max_len ?? undefined,
    onFocus: () => setFocused(true),
    onBlur: () => void commit(),
    onChange: (e: any) => {
      set({ typing: true })
      setLocal(e.target.value)
    },
    onKeyDown: (e: React.KeyboardEvent<HTMLInputElement>) => {
      if (e.key === "Escape") setLocal(committed)
      if (e.key === "Enter" && !f.multiline) e.currentTarget.blur()
    },
    className: cn(common.className, "px-[2px] text-black", focused ? "bg-white" : "text-transparent"),
    style: { ...common.style, fontSize: size, fontFamily: "Arial, Helvetica, sans-serif", textAlign: f.align, lineHeight: 1.15 },
  }
  if (f.multiline) return <textarea dir="auto" {...props} className={cn(props.className, "resize-none")} />
  return (
    <>
      <input {...props} type={f.password ? "password" : "text"} list={f.kind === "combo" ? `opts-${f.id}` : undefined} />
      {f.kind === "combo" && (
        <datalist id={`opts-${f.id}`}>{f.options.map((o) => <option key={o.value} value={o.label} />)}</datalist>
      )}
    </>
  )
}

type Box = { left: number; top: number; width: number; height: number }

/** Field box in Prepare Form: drag to move, corner to resize, double-click for properties. */
function Designer({ tab, f, t, shown }: { tab: Tab; f: Field; t: PageTransform; shown: number }) {
  const [drag, setDrag] = useState<{ size: boolean; from: Point; to: Point; moved?: boolean; /** Where it was let go. */ dropped?: Box } | null>(null)
  const hold = useHold(shown, () => setDrag(null))
  const chosen = tab.selected.includes(`field:${f.id}`)
  const b = t.box(f.rect)
  const at = (d: NonNullable<typeof drag>): Box => {
    if (d.dropped) return d.dropped
    const [dx, dy] = [d.to[0] - d.from[0], d.to[1] - d.from[1]]
    return d.size ? { ...b, width: Math.max(6, b.width + dx), height: Math.max(6, b.height + dy) } : { ...b, left: b.left + dx, top: b.top + dy }
  }
  useEscape(!!drag && !drag.dropped, () => setDrag(null))
  /** As it was before the drag, for the picture that is taken along. */
  const before = useRef(b)
  const start = (size: boolean) => (e: React.PointerEvent) => {
    if (e.button || drag) return
    e.stopPropagation()
    before.current = b
    endEditing()
    patchTab(tab.id, { selected: [`field:${f.id}`] })
    e.currentTarget.setPointerCapture(e.pointerId)
    setDrag({ size, from: [e.clientX, e.clientY], to: [e.clientX, e.clientY] })
  }
  const move = (e: React.PointerEvent) => {
    if (!drag || drag.dropped) return
    setDrag({ ...drag, to: [e.clientX, e.clientY], moved: drag.moved || Math.hypot(e.clientX - drag.from[0], e.clientY - drag.from[1]) > 3 })
  }
  const end = async (e: React.PointerEvent) => {
    if (!drag || drag.dropped) return
    if (!drag.moved) return setDrag(null)
    const now = at({ ...drag, to: [e.clientX, e.clientY] })
    setDrag({ ...drag, dropped: now })
    const done = await change<unknown>("form.update", { id: f.id, patch: { rect: normRect(t.toUser([now.left, now.top]), t.toUser([now.left + now.width, now.top + now.height])) } })
    if (done === undefined) setDrag(null)
    else hold(tabById(tab.id)?.doc.revision ?? 0)
  }
  const old = before.current
  const box = drag ? at(drag) : b
  return (
    <>
    {drag?.moved && (
      <Lifted tab={tab} page={f.page} t={t} item={{ ids: [f.id] }} by={[box.left - old.left, box.top - old.top]}
        stretch={[box.width / old.width, box.height / old.height]} />
    )}
    <div
      data-interactive
      data-field={f.name}
      data-field-id={f.id}
      className={cn("border-marker/70 bg-marker/10 text-marker absolute cursor-move overflow-hidden border text-[10px] leading-tight font-medium", chosen && "ring-marker ring-2")}
      style={box}
      onPointerDown={start(false)}
      onPointerMove={move}
      onPointerUp={(e) => void end(e)}
      onPointerCancel={() => !drag?.dropped && setDrag(null)}
      onDoubleClick={() => set({ dialog: { kind: "field", id: f.id } })}
    >
      <span className="px-1">{f.name}</span>
      {chosen && (
        <div className="bg-marker absolute right-0 bottom-0 size-2.5 cursor-nwse-resize" onPointerDown={start(true)} onPointerMove={move} onPointerUp={(e) => void end(e)} />
      )}
    </div>
    </>
  )
}
