/** The one dialog frame: title row, scrolling body, button row. Every dialog in the app uses it. */
import { useEffect, useRef, useState } from "react"
import { TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog"
import { Label } from "@/components/ui/label"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { set, useTab, type Tab } from "@/lib/store"
import { cn, formatPages, parsePages, plural } from "@/lib/utils"
import { selectedPages } from "@/tools/page-selection"

export const close = () => set({ dialog: null })

export function Modal({ title, note, width = 440, children, action, onAction, disabled, danger, cancel = "Cancel", onCancel = close, extra, flush }: {
  title: string
  note?: string
  width?: number
  children?: React.ReactNode
  /** Label of the main button; leave out for read-only dialogs. */
  action?: string
  onAction?: () => unknown
  disabled?: boolean
  danger?: boolean
  cancel?: string
  onCancel?: () => void
  /** Buttons at the left end of the button row. */
  extra?: React.ReactNode
  /** Body without padding. */
  flush?: boolean
}) {
  const [busy, setBusy] = useState(false)
  const alive = useRef(true)
  useEffect(() => {
    alive.current = true
    return () => void (alive.current = false)
  }, [])
  const run = async () => {
    if (busy || disabled) return
    setBusy(true)
    try {
      await onAction?.()
    } finally {
      if (alive.current) setBusy(false)
    }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onCancel()}>
      <DialogContent onOpenAutoFocus={(e) => {
        // Start at the first thing to fill in, not at an icon whose tooltip would pop up.
        const el = e.currentTarget as HTMLElement
        e.preventDefault()
        if (el.contains(document.activeElement)) return
        const first = el.querySelector<HTMLElement>("input:not([type=file]):not(:disabled), textarea, [role=combobox]") ?? el
        first.focus()
      }} className="flex max-h-[calc(100vh-2rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-none" style={{ width: `min(${width}px, calc(100vw - 2rem))` }}
        {...(!note && { "aria-describedby": undefined })}>
        <form className="contents" onSubmit={(e) => (e.preventDefault(), e.stopPropagation(), void run())}>
          <div className="grid shrink-0 gap-1.5 px-6 pt-5 pb-4">
            <DialogTitle className="pr-6 text-base leading-6">{title}</DialogTitle>
            {note && <DialogDescription className="text-[13px] text-pretty">{note}</DialogDescription>}
          </div>
          {children && <div className={cn("min-h-0 flex-1 overflow-y-auto", !flush && "grid content-start gap-4 px-6 pt-1 pb-5")}>{children}</div>}
          {(action || extra) && (
            <div className="flex h-15 shrink-0 items-center gap-2 border-t px-6">
              {extra}
              <span className="flex-1" />
              {action && <Button type="button" size="sm" variant="outline" className="min-w-20" disabled={busy} onClick={onCancel}>{cancel}</Button>}
              {action && <Button type="submit" size="sm" variant={danger ? "destructive" : "default"} className="min-w-20" disabled={busy || disabled}>{action}</Button>}
            </div>
          )}
        </form>
      </DialogContent>
    </Dialog>
  )
}
/** Dialogs that need a document; they close themselves when it goes away. */
export function WithTab({ children }: { children: (t: Tab) => React.ReactNode }) {
  const tab = useTab()
  useEffect(() => {
    if (!tab) close()
  }, [tab])
  return tab ? children(tab) : null
}
export function Labelled({ label, children }: { label: string; children: React.ReactNode }) {
  return <label className="grid gap-1.5 text-[13px]"><span className="text-muted-foreground">{label}</span>{children}</label>
}
export function Radios<T extends string>({ value, onChange, options, label, row }: { value: T; onChange: (v: T) => void; options: readonly (readonly [T, React.ReactNode])[]; label: string; row?: boolean }) {
  return (
    <RadioGroup aria-label={label} value={value} onValueChange={(v) => onChange(v as T)} className={row ? "flex flex-wrap gap-x-5 gap-y-2.5" : "gap-2.5"}>
      {options.map(([v, l]) => (
        <Label key={v} className="min-h-5 text-[13px] leading-snug font-normal"><RadioGroupItem value={v} />{l}</Label>
      ))}
    </RadioGroup>
  )
}

/** Page range picker. `pages` is undefined for the whole document and null while the text is unreadable. */
export function usePageRange(tab: Tab, start: "all" | "current" | "some" = "all") {
  const picked = selectedPages(tab.id)
  const [which, setWhich] = useState<"all" | "current" | "some">(picked.length && tab.organize ? "some" : start)
  const [text, setText] = useState(() => (picked.length ? formatPages(picked) : ""))
  const n = tab.doc.page_count
  const some = parsePages(text, n)
  const pages = which === "all" ? undefined : which === "current" ? [tab.view.page] : some
  const ui = (
    <Radios label="Pages" value={which} onChange={setWhich} options={[
      ["all", n === 1 ? "The page" : `All ${plural(n, "page")}`],
      ["current", `Current page (${tab.view.page + 1})`],
      ["some", (
        <span className="flex items-center gap-2">
          Pages
          <TextInput aria-label="Page range" aria-invalid={which === "some" && !!text && !some} placeholder={`1-${Math.min(3, n)}, ${n}`} className="w-40" value={text}
            onFocus={() => setWhich("some")} onChange={(e) => setText(e.target.value)} />
        </span>
      )],
    ]} />
  )
  return { pages, ok: pages !== null, count: pages === undefined ? n : (pages?.length ?? 0), ui }
}
