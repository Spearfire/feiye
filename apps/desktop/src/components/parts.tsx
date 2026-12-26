/** Small building blocks used across bars, panels and dialogs. All bar controls are 32px. */
import type { LucideIcon } from "lucide-react"
import { useId, useState } from "react"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { byId, isEnabled, runAction } from "@/lib/actions"
import type { Color } from "@/lib/types"
import { cn } from "@/lib/utils"

export function Tip({ label, keys, side = "bottom", children }: { label: string; keys?: string; side?: "top" | "bottom" | "left" | "right"; children: React.ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      <TooltipContent side={side} className="flex items-center gap-2">
        {label}
        {keys && <span className="opacity-60">{keys}</span>}
      </TooltipContent>
    </Tooltip>
  )
}
interface IconButtonProps extends Omit<React.ComponentProps<typeof Button>, "size"> {
  icon: LucideIcon
  label: string
  keys?: string
  side?: "top" | "bottom" | "left" | "right"
  pressed?: boolean
}
export function IconButton({ icon: Icon, label, keys, side, pressed, className, ...props }: IconButtonProps) {
  return (
    <Tip label={label} keys={keys} side={side}>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={label}
        aria-pressed={pressed}
        className={cn(pressed && "bg-primary/15 text-primary hover:bg-primary/20 hover:text-primary dark:hover:bg-primary/25", className)}
        {...props}
      >
        <Icon />
      </Button>
    </Tip>
  )
}
/** Button for an entry of the action table. */
export function ActionButton({ id, icon, ...rest }: { id: string } & Partial<IconButtonProps> & { icon: LucideIcon }) {
  const a = byId[id]
  return <IconButton icon={icon} label={a.label.replace("…", "")} keys={a.keys?.[0]} disabled={!isEnabled(a)} onClick={() => runAction(id)} {...rest} />
}

/** Label left, control right, fixed split so stacked rows line up. */
export function Row({ label, children, hint }: { label: string; children: React.ReactNode; hint?: string }) {
  return (
    <div className="grid grid-cols-[minmax(0,2fr)_minmax(0,3fr)] items-center gap-3">
      <span className="text-muted-foreground text-[13px]" title={hint}>{label}</span>
      <div className="flex min-w-0 items-center gap-2 [&>*]:min-w-0">{children}</div>
    </div>
  )
}
export function Section({ title, children, action }: { title?: string; children: React.ReactNode; action?: React.ReactNode }) {
  return (
    <section className="grid gap-3 border-b px-4 py-4 last:border-b-0">
      {title && (
        <header className="flex h-5 items-center justify-between">
          <h3 className="text-[13px] font-semibold">{title}</h3>
          {action}
        </header>
      )}
      {children}
    </section>
  )
}
export function Check({ label, checked, onChange, disabled }: { label: string; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  const id = useId()
  return (
    <div className="flex min-h-5 items-center gap-2">
      <Checkbox id={id} checked={checked} disabled={disabled} onCheckedChange={(v) => onChange(v === true)} />
      <Label htmlFor={id} className="text-[13px] leading-snug font-normal">{label}</Label>
    </div>
  )
}
export function Choice<T extends string | number>({ value, onChange, options, label, className, disabled }: {
  value: T
  onChange: (v: T) => void
  options: readonly (readonly [T, string])[]
  label: string
  className?: string
  disabled?: boolean
}) {
  return (
    <Select value={String(value)} disabled={disabled} onValueChange={(v) => onChange(options.find((o) => String(o[0]) === v)![0])}>
      <SelectTrigger size="sm" aria-label={label} className={cn("w-full text-[13px]", className)}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {options.map(([v, l]) => (
          <SelectItem key={String(v)} value={String(v)}>{l}</SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}
/** Number box that commits on blur or Enter, so half-typed values never apply. */
export function NumberInput({ value, onChange, min, max, step = 1, unit, label, disabled }: {
  value: number
  onChange: (v: number) => void
  min?: number
  max?: number
  step?: number
  unit?: string
  label: string
  disabled?: boolean
}) {
  const [draft, setDraft] = useState<string | null>(null)
  const commit = () => {
    if (draft == null) return
    const n = Number(draft.replace(",", "."))
    setDraft(null)
    if (draft.trim() && Number.isFinite(n)) onChange(Math.min(max ?? Infinity, Math.max(min ?? -Infinity, n)))
  }
  return (
    <div className="relative w-full">
      <Input
        aria-label={label}
        inputMode="decimal"
        disabled={disabled}
        className={cn("h-8 text-[13px] tabular-nums md:text-[13px]", unit && "pr-9")}
        value={draft ?? String(+value.toFixed(3))}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit()
          const dir = e.key === "ArrowUp" ? 1 : e.key === "ArrowDown" ? -1 : 0
          if (dir) {
            e.preventDefault()
            setDraft(null)
            onChange(Math.min(max ?? Infinity, Math.max(min ?? -Infinity, +(value + dir * step).toFixed(4))))
          }
        }}
      />
      {unit && <span className="text-muted-foreground pointer-events-none absolute inset-y-0 right-2.5 flex items-center text-xs">{unit}</span>}
    </div>
  )
}
export function TextInput(props: React.ComponentProps<typeof Input>) {
  return <Input {...props} className={cn("h-8 text-[13px] md:text-[13px]", props.className)} />
}

export const SWATCHES = [
  "#111827", "#64748b", "#ffffff", "#dc2626", "#ea580c", "#facc15", "#fde047",
  "#16a34a", "#0d9488", "#2563eb", "#1e3a8a", "#7c3aed", "#db2777", "#92400e",
]
export function ColorPicker({ value, onChange, label, none }: { value: Color | null; onChange: (c: any) => void; label: string; none?: boolean }) {
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button variant="outline" size="sm" aria-label={label} className="w-full justify-start gap-2 px-2.5 text-[13px] font-normal">
          <Swatch color={value} />
          <span className="tabular-nums">{value ?? "None"}</span>
        </Button>
      </PopoverTrigger>
      <PopoverContent className="w-auto p-3" align="end">
        <div className="grid grid-cols-7 gap-1.5">
          {SWATCHES.map((c) => (
            <button key={c} aria-label={c} aria-pressed={c === value} onClick={() => onChange(c)}
              className="aria-pressed:ring-ring size-7 rounded-md border ring-offset-1 outline-none focus-visible:ring-2 aria-pressed:ring-2" style={{ background: c }} />
          ))}
        </div>
        <div className="mt-3 flex items-center gap-2">
          <input type="color" aria-label="Custom color" value={value ?? "#000000"} onChange={(e) => onChange(e.target.value)} className="h-8 flex-1 rounded-md border bg-transparent p-1" />
          {none && <Button variant="outline" size="sm" onClick={() => onChange(null)}>None</Button>}
        </div>
      </PopoverContent>
    </Popover>
  )
}
export function Swatch({ color, className }: { color: Color | null; className?: string }) {
  return (
    <span className={cn("size-4 shrink-0 rounded-sm border", className)}
      style={{ background: color ?? "linear-gradient(135deg,transparent 46%,#dc2626 46%,#dc2626 54%,transparent 54%)" }} />
  )
}
export function EmptyNote({ children }: { children: React.ReactNode }) {
  return <p className="text-muted-foreground px-6 py-10 text-center text-[13px] text-balance">{children}</p>
}
