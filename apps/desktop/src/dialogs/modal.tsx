/** The one dialog frame: title row, scrolling body, button row. Every dialog in the app uses it. Its height is whole and its width even, so that two halves are whole as well. */
import { useEffect, useId, useRef, useState } from "react"
import { TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Field, FieldLabel } from "@/components/ui/field"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { get, set, useTab, type Tab } from "@/lib/store"
import { cn, formatPages, parsePages, plural } from "@/lib/utils"
import { viewer } from "@/viewer/api"
import { selectedPages } from "@/tools/page-selection"

export const close = () => set({ dialog: null })
/** Closes after success. A command that failed gives undefined, and what was typed must stay. */
export const closeIf = (result: unknown) => void (result !== undefined && close())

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
      <DialogContent onInteractOutside={(e) => {
        // The title bar moves and closes the window; the dialog stays as it is.
        if ((e.target as Element).closest?.("[data-bar=title]")) e.preventDefault()
      }} onOpenAutoFocus={(e) => {
        // Start at the first thing to fill in, not at an icon whose tooltip would pop up. A question
        // starts at its answer, the harmless one when the other cannot be taken back.
        const el = e.currentTarget as HTMLElement
        e.preventDefault()
        if (el.contains(document.activeElement)) return
        const first = el.querySelector<HTMLElement>("input:not([type=file]):not(:disabled), textarea, [role=combobox]") ?? el.querySelector<HTMLElement>(danger ? "[data-cancel]" : "[type=submit]:not(:disabled)") ?? el
        first.focus()
      }} onCloseAutoFocus={() => {
        // Whatever opened it may be gone. The keyboard then belongs to the document.
        setTimeout(() => document.activeElement === document.body && viewer()?.focus())
      }} className={cn("flex max-h-[calc(100vh-2*var(--bar)-1rem)] flex-col sm:max-w-none", flush && !action && !extra && "pb-0")} style={{ width: `round(down, min(${width}px, calc(100vw - 2rem)), calc(2 * var(--dot)))`, height: "calc-size(auto, round(up, size, var(--dot)))" }}
        {...(!note && { "aria-describedby": undefined })}>
        <form className="contents" onSubmit={(e) => (e.preventDefault(), e.stopPropagation(), void run())}>
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
            {note && <DialogDescription className="text-pretty">{note}</DialogDescription>}
          </DialogHeader>
          {children && <ScrollArea className={cn("-mx-4 flex-1", !flush && "-my-2")}>{flush ? children : <div className="grid content-start gap-4 px-4 py-2">{children}</div>}</ScrollArea>}
          {(action || extra) && (
            <DialogFooter className="flex-row items-center [&>button]:w-words">
              {extra}
              {action && (
                // Two buttons of one width.
                <div className="ml-auto grid shrink-0 w-words auto-cols-fr grid-flow-col gap-2">
                  <Button type="button" variant="outline" className="min-w-20" data-cancel disabled={busy} onClick={onCancel}>{cancel}</Button>
                  <Button type="submit" variant={danger ? "destructive" : "default"} className="min-w-20" disabled={busy || disabled}>{action}</Button>
                </div>
              )}
            </DialogFooter>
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
  return <Field><FieldLabel asChild><span>{label}</span></FieldLabel>{children}</Field>
}
export function Radios<T extends string>({ value, onChange, options, label, row }: { value: T; onChange: (v: T) => void; options: readonly (readonly [T, React.ReactNode])[]; label: string; row?: boolean }) {
  const id = useId()
  return (
    <RadioGroup aria-label={label} value={value} onValueChange={(v) => onChange(v as T)} className={row ? "flex w-auto gap-4" : undefined}>
      {options.map(([v, l]) => (
        <Field key={v} orientation="horizontal" className={row ? "w-auto" : undefined}>
          <RadioGroupItem value={v} id={`${id}${v}`} />
          <FieldLabel htmlFor={`${id}${v}`} className={cn("font-normal", row && "w-16")}>{l}</FieldLabel>
        </Field>
      ))}
    </RadioGroup>
  )
}

/** Page range picker. `pages` is undefined for the whole document and null while the text is unreadable. */
export function usePageRange(tab: Tab, start: "all" | "current" | "some" = "all") {
  const picked = selectedPages(tab.id)
  const [which, setWhich] = useState<"all" | "current" | "some">(picked.length && get().prefs.right === "pages" ? "some" : start)
  const [text, setText] = useState(() => (picked.length ? formatPages(picked) : ""))
  const n = tab.doc.page_count
  const some = parsePages(text, n)
  const pages = which === "all" ? undefined : which === "current" ? [tab.view.page] : some
  // With a single page there is nothing to choose.
  const ui = n === 1 ? null : (
    <Radios label="Pages" value={which} onChange={setWhich} options={[
      ["all", `All ${plural(n, "Page")}`],
      ["current", `Current Page (${tab.view.page + 1})`],
      ["some", (
        <span className="flex items-center gap-2">
          <span className="w-words">Pages</span>
          <TextInput aria-label="Page Range" aria-invalid={which === "some" && !!text && !some} placeholder={n > 4 ? `1-3, ${n}` : `1-${n}`} className="h-6 w-40" value={text}
            onFocus={() => setWhich("some")} onChange={(e) => setText(e.target.value)} />
        </span>
      )],
    ]} />
  )
  return { pages, ok: pages !== null, count: pages === undefined ? n : (pages?.length ?? 0), ui }
}
