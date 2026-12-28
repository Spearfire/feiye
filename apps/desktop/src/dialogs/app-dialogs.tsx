import { useEffect, useRef, useState } from "react"
import { toast } from "sonner"
import { Wordmark } from "@/components/wordmark"
import { ColorPicker, Check, Choice, Row, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList, CommandShortcut } from "@/components/ui/command"
import { Kbd } from "@/components/ui/kbd"
import { Progress } from "@/components/ui/progress"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Separator } from "@/components/ui/separator"
import { runAction, actions, isEnabled } from "@/lib/actions"
import { attempt, setLockdown, setPrefs } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { defaultColors, useStore, type AskState, type DialogState, type Tab } from "@/lib/store"
import { findPage, pageLabel } from "@/lib/pages"
import { checkForUpdate, installUpdate } from "@/lib/updates"
import { goTo } from "@/viewer/api"
import { fileName, plural } from "@/lib/utils"
import { close, Labelled, Modal } from "./modal"

type Of<K> = Extract<DialogState | AskState, { kind: K }>

export function PasswordDialog({ path, wrong, resolve }: Of<"password">) {
  const [pw, setPw] = useState("")
  return (
    <Modal title="Password needed" note={`${fileName(path)} is protected.`} action="Open" disabled={!pw} onAction={() => resolve(pw)} onCancel={() => resolve(null)}>
      <Labelled label="Password"><TextInput type="password" autoFocus aria-invalid={wrong && !pw} value={pw} onChange={(e) => setPw(e.target.value)} /></Labelled>
      {wrong && !pw && <p className="text-destructive text-xs/relaxed">That password did not work. Try again.</p>}
    </Modal>
  )
}
export function UnsavedDialog({ names, resolve }: Of<"unsaved">) {
  return (
    <Modal title={names.length > 1 ? `Save changes to ${names.length} documents?` : `Save changes to ${names[0]}?`} note="Your changes are lost if you don't save them." action="Save" onAction={() => resolve("save")} onCancel={() => resolve("cancel")}
      extra={<Button type="button" variant="outline" className="min-w-20" onClick={() => resolve("discard")}>Don't save</Button>}>
      {names.length > 1 && <ul className="grid gap-1 text-xs/relaxed">{names.map((n, i) => <li key={i} className="truncate">{n}</li>)}</ul>}
    </Modal>
  )
}
export function ConfirmDialog({ title, body, action, danger, resolve }: Of<"confirm">) {
  return <Modal title={title} note={body} action={action} danger={danger} onAction={() => resolve(true)} onCancel={() => resolve(false)} />
}
export function RedactionsDialog({ name, count, resolve }: Of<"redactions">) {
  return (
    <Modal title={`Apply ${plural(count, "redaction")} before saving?`} note={`${name} has areas marked for redaction. What is under them can still be read until the redactions are applied. Applying removes it for good.`}
      action="Apply and save" onAction={() => resolve("apply")} onCancel={() => resolve("cancel")}
      extra={<Button type="button" variant="outline" className="min-w-20" onClick={() => resolve("keep")}>Save with marks</Button>} />
  )
}
export function RecoverDialog({ names, resolve }: Of<"recover">) {
  return (
    <Modal title="Recover unsaved changes?" note="Feiye closed before these were saved. Recovered documents open with their changes, ready to save." action="Recover" cancel="Discard" onAction={() => resolve(true)} onCancel={() => resolve(false)}>
      <ul className="grid gap-1 text-xs/relaxed">{names.map((n, i) => <li key={i} className="truncate">{n}</li>)}</ul>
    </Modal>
  )
}
export function GotoDialog({ tab }: { tab: Tab }) {
  const [v, setV] = useState(pageLabel(tab, tab.view.page))
  const n = findPage(tab, v)
  const ok = n != null
  return (
    <Modal title="Go to page" width={320} action="Go" disabled={!ok} onAction={() => (close(), goTo(n!))}>
      <Labelled label={`Page, 1 to ${tab.doc.page_count.toLocaleString()}`}><TextInput autoFocus value={v} onFocus={(e) => e.target.select()} onChange={(e) => setV(e.target.value)} /></Labelled>
    </Modal>
  )
}
/** Every word typed must begin a word of the command or one of its other names. */
function match(value: string, search: string, keywords?: string[]) {
  const words = search.toLowerCase().split(/\s+/).filter(Boolean)
  const label = value.toLowerCase()
  const starts = (text: string, w: string) => text.startsWith(w) || text.includes(` ${w}`)
  if (words.every((w) => starts(label, w))) return label.startsWith(words[0] ?? "") ? 1 : 0.9
  const all = `${label} ${(keywords ?? []).join(" ").toLowerCase()}`
  return words.every((w) => starts(all, w)) ? 0.6 : 0
}
export function PaletteDialog() {
  // The list comes with the box: Enter right after typing has to find it.
  const open = actions.filter(isEnabled)
  return (
    <CommandDialog open onOpenChange={(o) => !o && close()} title="Find a command" description="Type to search every command" showCloseButton={false}>
      <Command filter={match}>
      <CommandInput placeholder="Find a command" />
      <CommandList>
        <CommandEmpty>No command matches.</CommandEmpty>
        {[...new Set(open.map((a) => a.group))].map((g) => (
          <CommandGroup key={g} heading={g}>
            {open.filter((a) => a.group === g).map((a) => (
              <CommandItem key={a.id} value={a.label} keywords={a.words ? [a.words, a.group] : [a.group]} onSelect={() => {
                close()
                // Let the palette give focus back before the command takes it.
                setTimeout(() => runAction(a.id), 0)
              }}>
                {a.label}
                {(a.keys || a.letter) && <CommandShortcut className="tracking-normal">{a.keys?.[0] ?? a.letter!.toUpperCase()}</CommandShortcut>}
              </CommandItem>
            ))}
          </CommandGroup>
        ))}
      </CommandList>
      </Command>
    </CommandDialog>
  )
}
export function ShortcutsDialog() {
  const single = useStore((s) => s.prefs.single_keys)
  const list = actions.filter((a) => a.keys || a.letter)
  return (
    <Modal title="Keyboard shortcuts" width={760}>
      <Check label="Pick tools with single letters" checked={single} onChange={(single_keys) => setPrefs({ single_keys })} />
      <div className="columns-2 gap-10">
        {[...new Set(list.map((a) => a.group))].map((g) => (
          <section key={g} className="mb-5 break-inside-avoid">
            <h3 className="mb-2 text-xs/relaxed font-semibold">{g}</h3>
            {list.filter((a) => a.group === g).map((a) => (
              <div key={a.id} className="flex h-7 items-center justify-between gap-3 text-xs/relaxed">
                <span className="truncate">{a.label.replace("…", "")}</span>
                <Kbd>{(a.keys?.[0] ?? a.letter!.toUpperCase()).replace("Arrow", "").replace("PageDown", "PgDn").replace("PageUp", "PgUp")}</Kbd>
              </div>
            ))}
          </section>
        ))}
      </div>
    </Modal>
  )
}
/** Kept when the box is left, and also when Escape closes the dialog around it. */
function AuthorBox() {
  const [name, setName] = useState(useStore.getState().prefs.author)
  const last = useRef(name)
  last.current = name.trim()
  const keep = () => last.current !== useStore.getState().prefs.author && setPrefs({ author: last.current })
  useEffect(() => () => void keep(), [])
  return <TextInput aria-label="Name on comments" placeholder="No name" value={name} onChange={(e) => setName(e.target.value)} onBlur={keep} />
}
export function SettingsDialog() {
  const p = useStore((s) => s.prefs)
  const same = JSON.stringify(p.colors) === JSON.stringify(defaultColors)
  const [isDefault, setDefault] = useState<boolean | null>(null)
  useEffect(() => void call<{ default_pdf_app: boolean }>("platform.info").then((i) => setDefault(i.default_pdf_app), () => {}), [])
  return (
    <Modal title="Settings" width={520}>
      <Row label="Theme"><Choice label="Theme" value={p.theme} onChange={(theme) => setPrefs({ theme })} options={[["system", "Match Windows"], ["light", "Light"], ["dark", "Dark"]]} /></Row>
      <Row label="Paper"><Choice label="Paper color" value={p.paper} onChange={(paper) => setPrefs({ paper })} options={[["normal", "As designed"], ["night", "Dark pages"], ["sepia", "Warm pages"]]} /></Row>
      <Row label="Open documents in"><Choice label="Page view" value={p.mode} onChange={(mode) => setPrefs({ mode })} options={[["continuous", "Scrolling"], ["single", "Single page"], ["double-continuous", "Two pages, scrolling"], ["double", "Two pages"]]} /></Row>
      <Row label="Zoom to"><Choice label="Zoom" value={p.fit} onChange={(fit) => setPrefs({ fit })} options={[["width", "Fit width"], ["page", "Fit page"], ["none", "Actual size"]]} /></Row>
      <Row label="Units"><Choice label="Units" value={p.units} onChange={(units) => setPrefs({ units })} options={[["mm", "Millimeters"], ["in", "Inches"], ["pt", "Points"]]} /></Row>
      <Row label="Name on comments"><AuthorBox /></Row>
      <Separator />
      {([["text", "Selected text"], ["frame", "Frames and handles"], ["fields", "Form fields"], ["hits", "Search results"]] as const).map(([k, label]) => (
        <Row key={k} label={label}><ColorPicker label={label} value={p.colors[k]} onChange={(c) => setPrefs({ colors: { ...p.colors, [k]: c } })} /></Row>
      ))}
      <Row label="Colors"><Button type="button" variant="outline" className="w-full" disabled={same} onClick={() => setPrefs({ colors: defaultColors })}>Back to the originals</Button></Row>
      <Separator />
      <div className="grid gap-3">
        <Check label="Drag page thumbnails to reorder pages" checked={p.drag_pages} onChange={(drag_pages) => setPrefs({ drag_pages })} />
        <Check label="Keep the tool selected after use" checked={p.sticky} onChange={(sticky) => setPrefs({ sticky })} />
        <Check label="Return to the page I was on" checked={p.restore} onChange={(restore) => setPrefs({ restore })} />
        <Check label="Highlight form fields" checked={p.highlight_fields} onChange={(highlight_fields) => setPrefs({ highlight_fields })} />
        <Check label="Pick tools with single letters" checked={p.single_keys} onChange={(single_keys) => setPrefs({ single_keys })} />
        <Check label="Lockdown: never connect to the internet" checked={p.lockdown} onChange={(on) => void setLockdown(on)} />
        <Check label="Get updates automatically" checked={p.update_check} disabled={p.lockdown} onChange={(update_check) => setPrefs({ update_check })} />
      </div>
      <Separator />
      <div className="flex items-center justify-between gap-4 text-xs/relaxed">
        <span className="text-muted-foreground text-pretty">{isDefault ? "Feiye opens your PDF files." : "Another app opens your PDF files."}</span>
        <Button type="button" variant="outline" className="w-words" disabled={isDefault !== false} onClick={() => void attempt(() => call("platform.set_default_app"))}>Make default</Button>
      </div>
    </Modal>
  )
}
export function AboutDialog() {
  const [version, setVersion] = useState("")
  useEffect(() => void host.version().then(setVersion), [])
  return (
    <Modal title="About" width={400}>
      <div className="grid justify-items-center gap-3 pb-2 text-center">
        <Wordmark className="mt-2 h-8 w-32" />
        <div><div lang="zh-Hans" className="text-sm">扉页</div><div className="text-muted-foreground text-xs/relaxed">Version {version}</div></div>
        <p className="text-muted-foreground max-w-72 text-xs/relaxed text-pretty">Your documents stay on this computer. There are no accounts and nothing is tracked. The app goes online only to get updates, and when a signature needs a timestamp. In lockdown it never does.</p>
        <Button type="button" variant="outline" className="w-words" onClick={() => (close(), void checkForUpdate(true))}>Check for updates</Button>
        <p className="text-muted-foreground max-w-80 text-xs text-pretty">Copyright © 2026 Feiye contributors. Free software under the GNU GPL v3, with no warranty. Pages are drawn by PDFium. Interface built with shadcn/ui.</p>
      </div>
    </Modal>
  )
}
export function UpdateDialog({ update }: Of<"update">) {
  const [progress, setProgress] = useState<number | null | undefined>(undefined)
  const go = async () => {
    setProgress(null)
    try {
      if (!(await installUpdate(update, setProgress))) setProgress(undefined)
    } catch {
      setProgress(undefined)
      close()
      toast.error("The update could not be installed. Try again later.")
    }
  }
  return (
    <Modal title={`Version ${update.version} is ready`} note="The app restarts and opens your documents again. You will be asked about unsaved changes first." action={progress === undefined ? "Update now" : "Updating"} cancel="Later" onAction={go}>
      {update.notes && <ScrollArea className="max-h-60"><div className="text-muted-foreground text-xs/relaxed whitespace-pre-wrap select-text">{update.notes}</div></ScrollArea>}
      {progress !== undefined && <Progress value={(progress ?? 0) * 100} aria-label="Download progress" />}
    </Modal>
  )
}
