import type { LucideIcon } from "lucide-react"
import { useId, useState } from "react"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Empty, EmptyDescription, EmptyHeader } from "@/components/ui/empty"
import { Field, FieldGroup, FieldLabel, FieldTitle } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { InputGroup, InputGroupAddon, InputGroupInput, InputGroupText } from "@/components/ui/input-group"
import { Kbd } from "@/components/ui/kbd"
import { Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Toggle } from "@/components/ui/toggle"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { byId, isEnabled, runAction } from "@/lib/actions"
import { useKey } from "@/lib/shortcuts"
import { cn } from "@/lib/utils"

export function Tip({ label, keys, side = "bottom", children }: { label: string; keys?: string; side?: "top" | "bottom" | "left" | "right"; children: React.ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      <TooltipContent side={side}>
        {label}
        {keys && <Kbd>{keys}</Kbd>}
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
export function IconButton({ icon: Icon, label, keys, side, pressed, className, variant, onClick, ...props }: IconButtonProps) {
  return (
    <Tip label={label} keys={keys} side={side}>
      {pressed === undefined ? (
        <Button variant={variant ?? "ghost"} size="icon" aria-label={label} className={className} onClick={onClick} {...props}><Icon /></Button>
      ) : (
        <span className={cn("inline-flex", className)}>
          <Toggle pressed={pressed} aria-label={label} className="w-7 [&_svg]:size-3.5!" disabled={props.disabled} onClick={onClick}><Icon /></Toggle>
        </span>
      )}
    </Tip>
  )
}
export function ActionButton({ id, icon, ...rest }: { id: string } & Partial<IconButtonProps> & { icon: LucideIcon }) {
  const a = byId[id]
  return <IconButton icon={icon} label={a.label.replace("…", "")} keys={useKey(id)} disabled={!isEnabled(a)} onClick={() => runAction(id)} {...rest} />
}

export function Row({ label, children, hint }: { label: string; children: React.ReactNode; hint?: string }) {
  return (
    <Field orientation="horizontal" className="grid grid-cols-[minmax(0,1fr)_round(calc((100%_-_8px)*0.6),4px)]">
      <FieldTitle className="font-normal" title={hint}>{label}</FieldTitle>
      <div className="flex min-w-0 items-center gap-2 [&>*]:min-w-0">{children}</div>
    </Field>
  )
}
export function Section({ title, children, action }: { title?: string; children: React.ReactNode; action?: React.ReactNode }) {
  return (
    <section className="border-b p-4 last:border-b-0">
      <FieldGroup className="gap-3">
        {title && (
          <header className="flex h-5 items-center justify-between">
            <h3 className="text-xs/relaxed font-medium">{title}</h3>
            {action}
          </header>
        )}
        {children}
      </FieldGroup>
    </section>
  )
}
export function Check({ label, checked, onChange, disabled }: { label: string; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  const id = useId()
  return (
    <Field orientation="horizontal" data-disabled={disabled}>
      <Checkbox id={id} checked={checked} disabled={disabled} onCheckedChange={(v) => onChange(v === true)} />
      <FieldLabel htmlFor={id} className="font-normal">{label}</FieldLabel>
    </Field>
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
      <SelectTrigger aria-label={label} className={cn("w-full", className)}>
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
export function GroupedChoice<T extends string>({ value, onChange, groups, label }: { value: T; onChange: (v: T) => void; groups: readonly (readonly [string, readonly (readonly [T, string])[]])[]; label: string }) {
  return (
    <Select value={value} onValueChange={(v) => onChange(v as T)}>
      <SelectTrigger aria-label={label} className="w-full"><SelectValue /></SelectTrigger>
      <SelectContent>
        {groups.map(([title, options]) => (
          <SelectGroup key={title}>
            <SelectLabel>{title}</SelectLabel>
            {options.map(([v, l]) => <SelectItem key={v} value={v}>{l}</SelectItem>)}
          </SelectGroup>
        ))}
      </SelectContent>
    </Select>
  )
}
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
    <InputGroup data-disabled={disabled}>
      <InputGroupInput
        aria-label={label}
        inputMode="decimal"
        disabled={disabled}
        className="tabular-nums"
        value={draft ?? String(+value.toFixed(3))}
        onFocus={(e) => e.target.select()}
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
      {unit && <InputGroupAddon align="inline-end"><InputGroupText>{unit}</InputGroupText></InputGroupAddon>}
    </InputGroup>
  )
}
export const TextInput = Input

export function EmptyNote({ children }: { children: React.ReactNode }) {
  return <Empty><EmptyHeader><EmptyDescription>{children}</EmptyDescription></EmptyHeader></Empty>
}
