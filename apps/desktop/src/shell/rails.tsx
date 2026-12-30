import {
  Bookmark, FileOutput, GitCompareArrows, Images, Layers, LayoutGrid, MessageSquare, MessageSquarePlus, Paperclip, PenLine, Ruler,
  Search, ShieldCheck, Signature, SquareDashedMousePointer, SquarePen, TextCursorInput, type LucideIcon,
} from "lucide-react"
import { createRef, memo } from "react"
import { createPortal } from "react-dom"
import { create } from "zustand"
import { useShallow } from "zustand/react/shallow"
import { IconButton } from "@/components/parts"
import { byId } from "@/lib/actions"
import { actionOf, moveIcon, shownIcons, togglePanel } from "@/lib/sides"
import { get, useStore, type Panel, type Side } from "@/lib/store"
import { clamp, cn, onEscape } from "@/lib/utils"

const ICONS: Record<Panel, LucideIcon> = {
  thumbnails: Images, outline: Bookmark, search: Search, comments: MessageSquare, attachments: Paperclip, layers: Layers, signatures: Signature,
  comment: MessageSquarePlus, sign: PenLine, edit: SquarePen, pages: LayoutGrid, form: TextCursorInput,
  redact: SquareDashedMousePointer, measure: Ruler, protect: ShieldCheck, export: FileOutput, compare: GitCompareArrows,
}
const SIDES: Side[] = ["left", "right"]
const [ICON, STEP, TOP, REACH, SLACK] = [28, 32, 8, 72, 5]
const SPRING = "cubic-bezier(0.3, 1.35, 0.5, 1)"

interface Drag {
  id: Panel
  /** Where the icon would land. */
  side: Side
  at: number
  start: [number, number]
  landing: boolean
}
const useDrag = create<{ drag: Drag | null }>(() => ({ drag: null }))
const held = createRef<HTMLDivElement>()
let moved = false

const place = ([x, y]: [number, number]) => `translate(${x}px, ${y}px)`
const railOf = (side: Side) => document.querySelector<HTMLElement>(`[data-rail=${side}]`)!
function slot(side: Side, at: number): [number, number] {
  const rail = railOf(side)
  const { left, top } = rail.getBoundingClientRect()
  return [left + rail.clientLeft + (rail.clientWidth - ICON) / 2, top + TOP - rail.scrollTop + at * STEP]
}

function grab(id: Panel, from: Side, index: number, e: React.PointerEvent<HTMLElement>) {
  moved = false
  if (e.button || useDrag.getState().drag) return
  const el = e.currentTarget
  const [x0, y0] = [e.clientX, e.clientY]
  const start = slot(from, index)
  const rest = Object.fromEntries(SIDES.map((s) => [s, shownIcons(get().prefs, s).filter((p) => p !== id)])) as Record<Side, Panel[]>
  let now = start
  const target = (x: number): Pick<Drag, "side" | "at"> => {
    for (const side of SIDES) {
      const r = railOf(side).getBoundingClientRect()
      if (Math.max(r.left - x, x - r.right) < REACH) return { side, at: clamp(Math.round((now[1] - slot(side, 0)[1]) / STEP), 0, rest[side].length) }
    }
    return { side: from, at: index }
  }
  const move = (ev: PointerEvent) => {
    const [dx, dy] = [ev.clientX - x0, ev.clientY - y0]
    if (!moved) {
      if (Math.hypot(dx, dy) < SLACK) return
      moved = true
      el.setPointerCapture(ev.pointerId)
      useDrag.setState({ drag: { id, side: from, at: index, start, landing: false } })
    }
    now = [start[0] + dx, start[1] + dy]
    if (held.current) held.current.style.transform = place(now)
    const to = target(ev.clientX)
    useDrag.setState(({ drag }) => (drag && (drag.side !== to.side || drag.at !== to.at) ? { drag: { ...drag, ...to } } : {}))
  }
  const finish = (keep: boolean) => async () => {
    removeEventListener("pointermove", move)
    removeEventListener("pointerup", drop)
    removeEventListener("pointercancel", cancel)
    forget()
    const { drag } = useDrag.getState()
    if (!moved || !drag) return
    const { side, at } = keep ? drag : { side: from, at: index }
    useDrag.setState({ drag: { ...drag, side, at, landing: true } })
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches
    await held.current?.animate([{ transform: place(now) }, { transform: place(slot(side, at)) }], { duration: calm ? 0 : 280, easing: SPRING, fill: "forwards" }).finished.catch(() => {})
    if (side !== from || at !== index) moveIcon(id, side, rest[side][at])
    useDrag.setState({ drag: null })
  }
  const [drop, cancel] = [finish(true), finish(false)]
  const forget = onEscape(cancel)
  addEventListener("pointermove", move)
  addEventListener("pointerup", drop)
  addEventListener("pointercancel", cancel)
}

/** The icon that is being moved. It lies above everything, because the bars cut off what leaves them. */
function Held({ drag }: { drag: Drag }) {
  const Icon = ICONS[drag.id]
  return createPortal(
    <div ref={held} data-held className="pointer-events-none fixed top-0 left-0 z-50" style={{ transform: place(drag.start) }}>
      <div className={cn("bg-popover ring-foreground/10 flex size-7 items-center justify-center rounded-md ring-1 transition-[scale,box-shadow] duration-200 starting:scale-100 starting:shadow-none", drag.landing ? "scale-100" : "scale-115 shadow-lg")}>
        <Icon className="size-3.5" />
      </div>
    </div>,
    document.body,
  )
}

const Rail = memo(function Rail({ side }: { side: Side }) {
  const open = useStore((s) => s.prefs[side])
  const icons = useStore(useShallow((s) => shownIcons(s.prefs, side)))
  const drag = useDrag((s) => s.drag)
  const rest = icons.filter((p) => p !== drag?.id)
  return (
    <nav aria-label={side === "left" ? "Left Side" : "Right Side"} data-rail={side}
      className={cn("bg-sidebar flex w-[var(--rail)] shrink-0 flex-col items-center gap-1 overflow-y-auto py-2 [scrollbar-width:none]", side === "left" ? "border-r" : "border-l")}>
      {icons.map((p, i) => {
        const away = p === drag?.id
        const k = rest.indexOf(p)
        const steps = drag && !away ? k + (drag.side === side && k >= drag.at ? 1 : 0) - i : 0
        return (
          <div key={p} className={cn("flex shrink-0", drag && "transition-transform duration-300", away && "cursor-grabbing opacity-0")}
            style={drag ? { transitionTimingFunction: SPRING, transform: `translateY(${steps * STEP}px)` } : undefined}
            onPointerDown={(e) => grab(p, side, i, e)} onClickCapture={(e) => moved && e.detail > 0 && e.stopPropagation()}>
            <IconButton icon={ICONS[p]} label={byId[actionOf(p)].label} side={side === "left" ? "right" : "left"} pressed={open === p} onClick={() => togglePanel(p)} />
          </div>
        )
      })}
      {drag && side === "left" && <Held drag={drag} />}
    </nav>
  )
})
export const LeftRail = () => <Rail side="left" />
export const RightRail = () => <Rail side="right" />
