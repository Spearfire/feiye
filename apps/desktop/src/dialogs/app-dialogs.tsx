import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Logo } from "@/components/logo"
import { TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList, CommandShortcut } from "@/components/ui/command"
import { Progress } from "@/components/ui/progress"
import { ScrollArea } from "@/components/ui/scroll-area"
import { runAction, actions, isEnabled } from "@/lib/actions"
import { host } from "@/lib/host"
import { firstKey } from "@/lib/shortcuts"
import { type AskState, type DialogState, type Tab } from "@/lib/store"
import { findPage, pageLabel } from "@/lib/pages"
import { checkForUpdate, installUpdate } from "@/lib/updates"
import { goTo } from "@/viewer/api"
import { fileName, plural } from "@/lib/utils"
import { close, Labelled, Modal } from "./modal"

type Of<K> = Extract<DialogState | AskState, { kind: K }>

export function PasswordDialog({ path, note, wrong, resolve }: Of<"password">) {
  const [pw, setPw] = useState("")
  const label = note ? "Certificate Password" : "Password"
  return (
    <Modal title="Password Needed" note={note ?? `${fileName(path)} is protected.`} action="Open" disabled={!pw} onAction={() => resolve(pw)} onCancel={() => resolve(null)}>
      <Labelled label={label}><TextInput type="password" aria-label={label} autoFocus aria-invalid={wrong && !pw} value={pw} onChange={(e) => setPw(e.target.value)} /></Labelled>
      {wrong && !pw && <p className="text-destructive text-xs/relaxed">That password did not work. Try again.</p>}
    </Modal>
  )
}
export function UnsavedDialog({ names, resolve }: Of<"unsaved">) {
  return (
    <Modal title={names.length > 1 ? `Save Changes to ${names.length} Documents?` : `Save Changes to ${names[0]}?`} note="Your changes are lost if you don't save them." action="Save" onAction={() => resolve("save")} onCancel={() => resolve("cancel")}
      extra={<Button type="button" variant="outline" className="min-w-20" onClick={() => resolve("discard")}>Don't Save</Button>}>
      {names.length > 1 && <ul className="grid gap-1 text-xs/relaxed">{names.map((n, i) => <li key={i} className="truncate">{n}</li>)}</ul>}
    </Modal>
  )
}
export function ConfirmDialog({ title, body, action, danger, resolve }: Of<"confirm">) {
  return <Modal title={title} note={body} action={action} danger={danger} onAction={() => resolve(true)} onCancel={() => resolve(false)} />
}
export function RedactionsDialog({ name, count, resolve }: Of<"redactions">) {
  return (
    <Modal title={`Apply ${plural(count, "Redaction")} Before Saving?`} note={`${name} has areas marked for redaction. What is under them can still be read until the redactions are applied. Applying removes it for good.`}
      action="Apply and Save" onAction={() => resolve("apply")} onCancel={() => resolve("cancel")}
      extra={<Button type="button" variant="outline" className="min-w-20" onClick={() => resolve("keep")}>Save with Marks</Button>} />
  )
}
export function RecoverDialog({ names, resolve }: Of<"recover">) {
  return (
    <Modal title="Recover Unsaved Changes?" note="Feiye closed before these were saved. Recovered documents open with their changes, ready to save." action="Recover" cancel="Discard" onAction={() => resolve(true)} onCancel={() => resolve(false)}>
      <ul className="grid gap-1 text-xs/relaxed">{names.map((n, i) => <li key={i} className="truncate">{n}</li>)}</ul>
    </Modal>
  )
}
export function GotoDialog({ tab }: { tab: Tab }) {
  const [v, setV] = useState(pageLabel(tab, tab.view.page))
  const n = findPage(tab, v)
  const ok = n != null
  return (
    <Modal title="Go to Page" width={320} action="Go" disabled={!ok} onAction={() => (close(), goTo(n!))}>
      <Labelled label={`Page, 1 to ${tab.doc.page_count.toLocaleString()}`}><TextInput autoFocus value={v} onFocus={(e) => e.target.select()} onChange={(e) => setV(e.target.value)} /></Labelled>
    </Modal>
  )
}
function match(value: string, search: string, keywords?: string[]) {
  const words = search.toLowerCase().split(/\s+/).filter(Boolean)
  const label = value.toLowerCase()
  const starts = (text: string, w: string) => text.startsWith(w) || text.includes(` ${w}`)
  if (words.every((w) => starts(label, w))) return label.startsWith(words[0] ?? "") ? 1 : 0.9
  const all = `${label} ${(keywords ?? []).join(" ").toLowerCase()}`
  return words.every((w) => starts(all, w)) ? 0.6 : 0
}
export function PaletteDialog() {
  const open = actions.filter(isEnabled)
  return (
    <CommandDialog open onOpenChange={(o) => !o && close()} title="Find a Command" description="Type to search every command" showCloseButton={false}>
      <Command filter={match}>
      <CommandInput placeholder="Find a Command" />
      <CommandList>
        <CommandEmpty>No command matches.</CommandEmpty>
        {[...new Set(open.map((a) => a.group))].map((g) => (
          <CommandGroup key={g} heading={g}>
            {open.filter((a) => a.group === g).map((a) => (
              <CommandItem key={a.id} value={a.label} keywords={a.words ? [a.words, a.group] : [a.group]} onSelect={() => {
                close()
                setTimeout(() => runAction(a.id), 0)
              }}>
                {a.label}
                {firstKey(a.id) && <CommandShortcut className="tracking-normal">{firstKey(a.id)}</CommandShortcut>}
              </CommandItem>
            ))}
          </CommandGroup>
        ))}
      </CommandList>
      </Command>
    </CommandDialog>
  )
}
const ENGINES = [
  ["Apollo", "Showing Pages and Search"], ["Argus", "Measuring"], ["Atlas", "Files, Undo and Saving"], ["Cerberus", "Passwords and Signatures"], ["Lethe", "Redaction"],
  ["Mercury", "Converting and Comparing"], ["Phoenix", "Printing"], ["Siren", "Comments and Drawings"], ["Sphinx", "Forms"], ["Veritas", "Finding Hidden Text"], ["Vulcan", "Pages, Text and Pictures"],
] as const
export function AboutDialog() {
  const [version, setVersion] = useState("")
  useEffect(() => void host.version().then(setVersion), [])
  return (
    <Modal title="About" width={400}>
      <div className="grid justify-items-center gap-3 pb-2 text-center">
        <Logo size="large" className="mt-2" />
        <div><div className="text-sm">Feiye</div><div className="text-muted-foreground text-xs/relaxed">Version {version}</div></div>
        <p className="text-muted-foreground max-w-72 text-xs/relaxed text-pretty">Your documents stay on this computer. There are no accounts and nothing is tracked. The app goes online only to get updates, and when you ask for a timestamp or for long-term proofs of a signature. In Lockdown Mode it never does.</p>
        <Button type="button" variant="outline" className="w-words" onClick={() => (close(), void checkForUpdate(true))}>Check for Updates</Button>
        <section aria-label="Engines" className="w-72 text-xs">
          <h3 className="mb-1 leading-6 font-semibold">The Engines Inside</h3>
          <dl>
            {ENGINES.map(([name, job]) => <div key={name} className="flex h-6 items-center justify-between"><dt>{name}</dt><dd className="text-muted-foreground">{job}</dd></div>)}
          </dl>
        </section>
        <p className="text-muted-foreground max-w-80 text-xs text-pretty">Copyright © 2026 Feiye contributors. Free software under the GNU GPL v3, with no warranty. Pages are drawn by PDFium. Interface built with shadcn/ui.</p>
      </div>
    </Modal>
  )
}
export function UpdateDialog({ update }: Of<"update">) {
  const changes = update.notes.split(/\r?\n|•/).map((l) => l.replace(/^\s*[-*]\s+/, "").trim()).filter(Boolean)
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
    <Modal title={`Version ${update.version} Is Ready`} note="The app restarts and opens your documents again. You will be asked about unsaved changes first." action={progress === undefined ? "Update Now" : "Updating"} cancel="Later" onAction={go}>
      {changes.length > 0 && (
        <section className="grid gap-2">
          <h3 className="text-sm font-medium">Changelog</h3>
          <ScrollArea className="max-h-60"><ul className="text-muted-foreground marker:text-foreground/40 grid list-disc gap-1 pr-3 pl-4 text-xs/relaxed text-pretty select-text">{changes.map((c, i) => <li key={i}>{c}</li>)}</ul></ScrollArea>
        </section>
      )}
      {progress !== undefined && <Progress value={(progress ?? 0) * 100} aria-label="Download Progress" />}
    </Modal>
  )
}
