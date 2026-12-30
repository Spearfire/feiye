import { useEffect, useRef, useState } from "react"
import { ColorPicker } from "@/components/color-picker"
import { Check, Choice, Row, TextInput } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { FieldDescription } from "@/components/ui/field"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Separator } from "@/components/ui/separator"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { byId, runAction } from "@/lib/actions"
import { attempt, setLockdown, setPrefs, setPrivate } from "@/lib/docs"
import { call } from "@/lib/host"
import { resetIcons, showHistory } from "@/lib/sides"
import { defaultColors, defaultPrefs, styleFor, TOOLS, useStore, type Prefs } from "@/lib/store"
import { checkForUpdate } from "@/lib/updates"
import { close, Modal } from "./modal"

const useFixed = (k: keyof Prefs) => useOne("managed").includes(k)
const useOne = <K extends keyof Prefs>(k: K) => useStore((s) => s.prefs[k])
function Switch({ of, label, disabled }: { of: { [K in keyof Prefs]: Prefs[K] extends boolean ? K : never }[keyof Prefs]; label: string; disabled?: boolean }) {
  return <Check label={label} checked={useOne(of)} disabled={useFixed(of) || disabled} onChange={(on) => setPrefs({ [of]: on })} />
}
function TextSetting({ of, label, placeholder, disabled }: { of: "author" | "timestamp_server"; label: string; placeholder: string; disabled?: boolean }) {
  const saved = useOne(of)
  const fixed = useFixed(of)
  const [text, setText] = useState(saved)
  const last = useRef(text)
  last.current = text.trim()
  const keep = () => last.current !== useStore.getState().prefs[of] && setPrefs({ [of]: last.current })
  useEffect(() => () => void keep(), [])
  useEffect(() => setText(saved), [saved])
  return <TextInput aria-label={label} placeholder={placeholder} disabled={fixed || disabled} value={text} onChange={(e) => setText(e.target.value)} onBlur={keep} />
}

function General() {
  const [mode, fit, units] = [useOne("mode"), useOne("fit"), useOne("units")]
  const [isDefault, setDefault] = useState<boolean | null>(null)
  useEffect(() => void call<{ default_pdf_app: boolean }>("platform.info").then((i) => setDefault(i.default_pdf_app), () => {}), [])
  return (
    <>
      <Row label="Open Documents In"><Choice label="Page View" value={mode} onChange={(mode) => setPrefs({ mode })} options={[["continuous", "Scrolling"], ["single", "Single Page"], ["double-continuous", "Two Pages, Scrolling"], ["double", "Two Pages"]]} /></Row>
      <Row label="Zoom To"><Choice label="Zoom" value={fit} onChange={(fit) => setPrefs({ fit })} options={[["width", "Fit Width"], ["page", "Fit Page"], ["none", "Actual Size"]]} /></Row>
      <Row label="Units"><Choice label="Units" value={units} onChange={(units) => setPrefs({ units })} options={[["mm", "Millimeters"], ["in", "Inches"], ["pt", "Points"]]} /></Row>
      <Row label="Name on Comments"><TextSetting of="author" label="Name on Comments" placeholder="No Name" /></Row>
      <Separator />
      <Switch of="restore" label="Return to the Page I Was On" disabled={useOne("private")} />
      <Switch of="drag_pages" label="Drag Page Thumbnails to Reorder Pages" />
      <Switch of="sticky" label="Keep the Tool Selected After Use" />
      <Switch of="single_keys" label="Pick Tools with Single Letters" />
      <Switch of="stamps_at_cursor" label="Paste Stamps at the Cursor" />
      <Separator />
      <Row label="Keyboard Shortcuts"><Button type="button" variant="outline" className="w-full" onClick={() => runAction("help.shortcuts")}>Change</Button></Row>
      <Row label="Default PDF App"><Button type="button" variant="outline" className="w-full" disabled={isDefault !== false} onClick={() => void attempt(() => call("platform.set_default_app"))}>{isDefault ? "Feiye Is the Default" : "Make Default"}</Button></Row>
    </>
  )
}

const TOOL_COLORS = ["highlight", "underline", "strikeout", "squiggly", "note", "ink", "line", "square"] as const
function Appearance() {
  const p = useStore((s) => s.prefs)
  const styled = TOOL_COLORS.some((t) => styleFor(p, t).color !== styleFor(defaultPrefs, t).color)
  const same = !styled && JSON.stringify(p.colors) === JSON.stringify(defaultColors)
  const colors = (which: Record<string, string>) => Object.fromEntries(Object.entries(which).map(([t, color]) => [t, { ...p.styles[t], color }]))
  return (
    <>
      <Row label="Theme"><Choice label="Theme" value={p.theme} onChange={(theme) => setPrefs({ theme })} options={[["system", "Match Windows"], ["light", "Light"], ["dark", "Dark"]]} /></Row>
      <Row label="Paper"><Choice label="Paper Color" value={p.paper} onChange={(paper) => setPrefs({ paper })} options={[["normal", "As Designed"], ["night", "Dark Pages"], ["sepia", "Warm Pages"]]} /></Row>
      <Separator />
      {TOOL_COLORS.map((t) => (
        <Row key={t} label={byId[`tool.${t}`].label}><ColorPicker label={byId[`tool.${t}`].label} value={styleFor(p, t).color} onChange={(c) => setPrefs({ styles: { ...p.styles, ...colors({ [t]: c }) } })} /></Row>
      ))}
      <Separator />
      {([["text", "Selected Text"], ["hits", "Search Results"], ["fields", "Form Fields"], ["frame", "Frames and Handles"]] as const).map(([k, label]) => (
        <Row key={k} label={label}><ColorPicker label={label} value={p.colors[k]} onChange={(c) => setPrefs({ colors: { ...p.colors, [k]: c } })} /></Row>
      ))}
      <Row label="All Colors"><Button type="button" variant="outline" className="w-full" disabled={same} onClick={() =>
        setPrefs({ colors: defaultColors, styles: { ...p.styles, ...colors(Object.fromEntries(TOOL_COLORS.map((t) => [t, styleFor(defaultPrefs, t).color]))) } })}>Back to the Originals</Button></Row>
    </>
  )
}

function Features() {
  const moved = JSON.stringify(useOne("sides")) !== JSON.stringify(defaultPrefs.sides)
  const [hidden, history, side] = [useOne("hidden_tools"), useOne("history"), useOne("history_side")]
  return (
    <>
      <Switch of="palette" label="Search Commands" />
      <Switch of="theme_button" label="Light and Dark Button" />
      <Switch of="status_bar" label="Status Bar" />
      <Switch of="selection_bar" label="Toolbar Beside Selected Text" />
      <Switch of="highlight_fields" label="Highlight Form Fields" />
      <Switch of="history" label="History" />
      <Row label="History Side"><Choice label="History Side" value={side} disabled={!history} onChange={showHistory} options={[["left", "Left"], ["right", "Right"]]} /></Row>
      <Separator />
      <FieldDescription>Drag an icon at the side of the window to move it, also to the other side.</FieldDescription>
      <Row label="Side Icons"><Button type="button" variant="outline" className="w-full" disabled={!moved} onClick={resetIcons}>Reset Positions</Button></Row>
      <Separator />
      <FieldDescription>Tools at the sides of the window. The Tools menu always has all of them.</FieldDescription>
      <div className="grid grid-cols-2 gap-4">
        {TOOLS.map((t) => <Check key={t} label={byId[`open.${t}`].label} checked={!hidden.includes(t)} onChange={(on) => setPrefs({ hidden_tools: on ? hidden.filter((x) => x !== t) : [...hidden, t] })} />)}
      </div>
    </>
  )
}

function Privacy() {
  const [lockdown, traceless] = [useOne("lockdown"), useOne("private")]
  const server = useOne("timestamp_server")
  const managed = useOne("managed")
  return (
    <>
      {managed.length > 0 && <FieldDescription>Your organization manages some of these settings, so they cannot be changed here.</FieldDescription>}
      <Check label="Lockdown Mode" checked={lockdown} disabled={managed.includes("lockdown")} onChange={(on) => void setLockdown(on)} />
      <FieldDescription className="-mt-2 pl-6">Feiye makes no connections to the internet at all. Updates, timestamps, long-term proofs and web links are off.</FieldDescription>
      <Check label="Private Mode" checked={traceless} disabled={managed.includes("private")} onChange={(on) => void setPrivate(on)} />
      <FieldDescription className="-mt-2 pl-6">Feiye remembers no recent files and keeps no copies of unsaved work. What you copy stays out of the clipboard history of Windows and off your other devices.</FieldDescription>
      <Switch of="hide_screen" label="Hide from Screen Sharing" />
      <FieldDescription className="-mt-2 pl-6">Others cannot see Feiye in screenshots, recordings or shared screens.</FieldDescription>
      <Separator />
      <Switch of="update_check" label="Get Updates Automatically" disabled={lockdown} />
      <Row label="Updates"><Button type="button" variant="outline" className="w-full" disabled={lockdown} onClick={() => (close(), void checkForUpdate(true))}>Check for Updates</Button></Row>
      <Separator />
      <Row label="Timestamp Server"><TextSetting of="timestamp_server" label="Timestamp Server" placeholder="None" disabled={lockdown} /></Row>
      <Row label="Trusted Server"><Button type="button" variant="outline" className="w-full" disabled={lockdown || managed.includes("timestamp_server") || server === defaultPrefs.timestamp_server} onClick={() => setPrefs({ timestamp_server: defaultPrefs.timestamp_server })}>Use DigiCert</Button></Row>
      <FieldDescription>Confirms when a document was signed. It receives a checksum, never the document. Leave it empty to sign without one.</FieldDescription>
    </>
  )
}

const PARTS = [["general", "General", General], ["appearance", "Appearance", Appearance], ["features", "Features", Features], ["privacy", "Privacy and Updates", Privacy]] as const
export function SettingsDialog() {
  return (
    <Modal title="Settings" width={720} flush>
      <Tabs orientation="vertical" defaultValue="general" className="h-[min(480px,calc(100vh-10rem))] gap-0 border-t">
        <TabsList variant="line" aria-label="Settings" className="h-full! w-48 shrink-0 justify-start gap-1 border-r p-3">
          {PARTS.map(([id, label]) => <TabsTrigger key={id} value={id} className="data-active:bg-muted! h-8 flex-none justify-start px-3 after:hidden">{label}</TabsTrigger>)}
        </TabsList>
        {PARTS.map(([id, , Part]) => (
          <TabsContent key={id} value={id} className="min-h-0 min-w-0"><ScrollArea className="h-full"><div className="grid content-start gap-4 p-4"><Part /></div></ScrollArea></TabsContent>
        ))}
      </Tabs>
    </Modal>
  )
}
