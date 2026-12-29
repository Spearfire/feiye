import { Pipette } from "lucide-react"
import { useEffect, useState } from "react"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import { Slider } from "@/components/ui/slider"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { fromHex, readHex, toHex, type Hsv } from "@/lib/colors"
import type { Color } from "@/lib/types"
import { clamp, cn } from "@/lib/utils"

export const SWATCHES = [
  "#111827", "#64748b", "#ffffff", "#dc2626", "#ea580c", "#facc15", "#fde047",
  "#16a34a", "#0d9488", "#2563eb", "#1e3a8a", "#7c3aed", "#db2777", "#92400e",
]
declare const EyeDropper: undefined | (new () => { open(): Promise<{ sRGBHex: string }> })
const HUES = "linear-gradient(to right,#f00,#ff0,#0f0,#0ff,#00f,#f0f,#f00)"

export function ColorPicker({ value, onChange, label, none, className }: { value: Color | null; onChange: (c: any) => void; label: string; none?: boolean; className?: string }) {
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button type="button" variant="outline" aria-label={label} className={cn("w-full justify-start font-normal", className)}>
          <Swatch color={value} />
          <span className="tabular-nums">{value ?? "None"}</span>
        </Button>
      </PopoverTrigger>
      <PopoverContent className="w-auto gap-3 p-3" align="end" aria-label={label}>
        <Mixer value={value} onChange={onChange}>
          {none && <Button type="button" variant="outline" className="w-14" onClick={() => onChange(null)}>None</Button>}
        </Mixer>
        <SwatchGroup label={label} value={value} onChange={onChange} colors={SWATCHES} />
      </PopoverContent>
    </Popover>
  )
}

function Mixer({ value, onChange, children }: { value: Color | null; onChange: (c: Color) => void; children?: React.ReactNode }) {
  const [mix, setMix] = useState<Hsv>(() => fromHex(value ?? "#000000"))
  const [typed, setTyped] = useState<string | null>(null)
  useEffect(() => {
    if (value) setMix((m) => (toHex(m) === value.toLowerCase() ? m : fromHex(value)))
  }, [value])
  const pick = (next: Hsv) => {
    setMix(next)
    if (toHex(next) !== value?.toLowerCase()) onChange(toHex(next))
  }
  const enter = () => {
    const c = typed == null ? null : readHex(typed)
    setTyped(null)
    if (c) pick(fromHex(c))
  }
  const under = (e: React.PointerEvent): Hsv => {
    const r = e.currentTarget.getBoundingClientRect()
    return { ...mix, s: clamp((e.clientX - r.left) / r.width, 0, 1), v: 1 - clamp((e.clientY - r.top) / r.height, 0, 1) }
  }
  return (
    <>
      <div
        role="slider"
        tabIndex={0}
        aria-label="Saturation and Brightness"
        aria-valuenow={Math.round(mix.s * 100)}
        aria-valuetext={`Saturation ${Math.round(mix.s * 100)}%, brightness ${Math.round(mix.v * 100)}%`}
        className="focus-visible:ring-ring/50 relative h-32 w-full cursor-crosshair touch-none rounded-md outline-none focus-visible:ring-2"
        style={{ background: `linear-gradient(to top,#000,transparent),linear-gradient(to right,#fff,hsl(${mix.h} 100% 50%))` }}
        onPointerDown={(e) => {
          if (e.button) return
          e.currentTarget.setPointerCapture(e.pointerId)
          setMix(under(e))
        }}
        onPointerMove={(e) => e.buttons & 1 && setMix(under(e))}
        onPointerUp={(e) => pick(under(e))}
        onKeyDown={(e) => {
          const step = e.shiftKey ? 0.1 : 0.01
          const by = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] }[e.key]
          if (!by) return
          e.preventDefault()
          pick({ ...mix, s: clamp(mix.s + by[0], 0, 1), v: clamp(mix.v + by[1], 0, 1) })
        }}
      >
        <span className="pointer-events-none absolute size-3 -translate-1/2 rounded-full border-2 border-white shadow-[0_0_0_1px_rgb(0_0_0/50%)]" style={{ left: `${mix.s * 100}%`, top: `${(1 - mix.v) * 100}%`, background: toHex(mix) }} />
      </div>
      <Slider aria-label="Hue" min={0} max={360} value={[mix.h]} onValueChange={([h]) => setMix({ ...mix, h })} onValueCommit={([h]) => pick({ ...mix, h })}
        className="h-3 [&_[data-slot=slider-range]]:bg-transparent [&_[data-slot=slider-track]]:h-2! [&_[data-slot=slider-track]]:bg-(image:--hues)" style={{ "--hues": HUES } as React.CSSProperties} />
      <div className="flex items-center gap-2">
        {typeof EyeDropper !== "undefined" && (
          <IconButton type="button" icon={Pipette} label="Pick a Color from the Screen" variant="outline" onClick={() => void new EyeDropper!().open().then((c) => pick(fromHex(c.sRGBHex)), () => {})} />
        )}
        <Input aria-label="Color Code" spellCheck={false} maxLength={7} className="w-0 min-w-0 flex-1 tabular-nums" value={typed ?? toHex(mix)} onFocus={(e) => e.target.select()} onChange={(e) => setTyped(e.target.value)} onBlur={enter}
          onKeyDown={(e) => e.key === "Enter" && (e.preventDefault(), enter())} />
        {children}
      </div>
    </>
  )
}

export function SwatchGroup({ value, onChange, colors, label }: { value: Color | null; onChange: (c: any) => void; colors: string[]; label: string }) {
  return (
    <ToggleGroup type="single" aria-label={label} value={value ?? ""} onValueChange={(c) => c && onChange(c)} spacing={1} className={colors.length >= 7 ? "grid grid-cols-7" : undefined}>
      {colors.map((c) => <ToggleGroupItem key={c} value={c} aria-label={c} className="size-6 min-w-0 px-0"><Swatch color={c} /></ToggleGroupItem>)}
    </ToggleGroup>
  )
}
function Swatch({ color }: { color: Color | null }) {
  return (
    <span className="size-4 shrink-0 rounded-sm border"
      style={{ background: color ?? "linear-gradient(135deg,transparent 46%,var(--destructive) 46%,var(--destructive) 54%,transparent 54%)" }} />
  )
}
