import { Eye, EyeOff, SlidersHorizontal, WandSparkles } from "lucide-react"
import { useState } from "react"
import { Check, Choice, NumberInput, Row } from "@/components/parts"
import { FieldDescription, FieldError } from "@/components/ui/field"
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group"
import { Popover, PopoverAnchor, PopoverContent, PopoverTitle, PopoverTrigger } from "@/components/ui/popover"
import { setPrefs } from "@/lib/docs"
import { KINDS, LONGEST, makePassword, shortest, type PasswordStyle } from "@/lib/passwords"
import { useStore } from "@/lib/store"

export interface Permissions {
  print: "none" | "low" | "high"
  change: "none" | "assemble" | "fill" | "comment" | "any"
  copy: boolean
  accessibility: boolean
}
export const EVERYTHING: Permissions = { print: "high", change: "any", copy: true, accessibility: true }

export function Limits({ value, onChange }: { value: Permissions; onChange: (p: Permissions) => void }) {
  return (
    <>
      <Row label="Printing"><Choice label="Printing" value={value.print} onChange={(print) => onChange({ ...value, print })} options={[["high", "Allowed"], ["low", "Low Resolution Only"], ["none", "Not Allowed"]]} /></Row>
      <Row label="Changes"><Choice label="Changes" value={value.change} onChange={(change) => onChange({ ...value, change })} options={[["any", "Anything Except Extracting"], ["comment", "Comments and Form Filling"], ["fill", "Form Filling and Signing"], ["assemble", "Page Organizing"], ["none", "None"]]} /></Row>
      <Check label="Allow Copying Text and Images" checked={value.copy} onChange={(copy) => onChange({ ...value, copy })} />
      <Check label="Allow Screen Readers" checked={value.accessibility} onChange={(accessibility) => onChange({ ...value, accessibility })} />
    </>
  )
}

function PasswordOptions({ style, onChange }: { style: PasswordStyle; onChange: (s: PasswordStyle) => void }) {
  const least = shortest(style)
  const only = KINDS.filter(([k]) => style[k]).length === 1
  const put = (patch: Partial<PasswordStyle>) => {
    const next = { ...style, ...patch }
    onChange({ ...next, length: Math.max(next.length, shortest(next)) })
  }
  return (
    <>
      <PopoverTrigger asChild><InputGroupButton size="icon-xs" aria-label="Password Options" title="Password Options"><SlidersHorizontal /></InputGroupButton></PopoverTrigger>
      <PopoverContent align="end" className="gap-3 p-4">
        <PopoverTitle>Password Options</PopoverTitle>
        <Row label="Length"><NumberInput label="Password Length" min={least} max={LONGEST} value={style.length} onChange={(length) => put({ length: Math.round(length) })} /></Row>
        {KINDS.map(([k, label]) => <Check key={k} label={label} checked={style[k]} disabled={only && style[k]} onChange={(on) => put({ [k]: on })} />)}
        <Check label="Avoid Ambiguous Characters" checked={style.clear} onChange={(clear) => put({ clear })} />
        <FieldDescription>At least {least} characters with these choices, so that it stays hard to guess.</FieldDescription>
      </PopoverContent>
    </>
  )
}

export function useProtection() {
  const [open, setOpen] = useState("")
  const [again, setAgain] = useState("")
  const [limit, setLimit] = useState(false)
  const [owner, setOwner] = useState("")
  const [perms, setPerms] = useState(EVERYTHING)
  const [algorithm, setAlgorithm] = useState<"aes256" | "aes128">("aes256")
  const [hideMetadata, setHideMetadata] = useState(true)
  const [shown, setShown] = useState(false)
  const [had, setHad] = useState(false)
  const [drop, setDrop] = useState(false)
  const password = useStore((s) => s.prefs.password)
  const generate = (style: PasswordStyle) => {
    // Older encryption only reads the first 32 characters.
    setOpen(makePassword(style, algorithm === "aes128" ? 32 : undefined))
    setShown(true)
  }

  const mismatch = !shown && !!again && open !== again
  const same = limit && !!open && owner === open
  const ok = ((!!open && (shown || open === again)) || (!open && limit && (!had || drop))) && (!limit || !!owner) && !same
  const secret = (label: string, value: string, change: (v: string) => void, extra?: React.ReactNode, invalid?: boolean) => (
    <Row label={label}>
      <Popover><PopoverAnchor asChild><InputGroup>
        <InputGroupInput type={shown ? "text" : "password"} aria-label={label} aria-invalid={invalid} autoComplete="new-password" value={value} onChange={(e) => change(e.target.value)} />
        {extra}
      </InputGroup></PopoverAnchor></Popover>
    </Row>
  )
  const ui = (
    <>
      {secret("Password to Open", open, setOpen, (
        <InputGroupAddon align="inline-end">
          <InputGroupButton size="icon-xs" aria-label="Generate a Password" title="Generate a Password" onClick={() => generate(password)}><WandSparkles /></InputGroupButton>
          <PasswordOptions style={password} onChange={(style) => (setPrefs({ password: style }), generate(style))} />
          <InputGroupButton size="icon-xs" aria-label={shown ? "Hide Passwords" : "Show Passwords"} title={shown ? "Hide Passwords" : "Show Passwords"} onClick={() => setShown(!shown)}>{shown ? <EyeOff /> : <Eye />}</InputGroupButton>
        </InputGroupAddon>
      ))}
      {open && !shown && secret("Repeat It", again, setAgain, undefined, mismatch)}
      {mismatch ? <FieldError>The passwords are different.</FieldError>
        : open && <FieldDescription>{open.length >= 12 ? "There is no way to recover a forgotten password." : "Longer is safer: use at least 12 characters. There is no way to recover it."}</FieldDescription>}
      {had && !open && (
        <>
          <FieldDescription>This document has a password to open. Type it again to keep it, or a new one to change it.</FieldDescription>
          <Check label="Let Anyone Open It from Now On" checked={drop} onChange={setDrop} />
        </>
      )}
      <Check label="Limit What Others Can Do" checked={limit} onChange={setLimit} />
      {limit && (
        <>
          {secret("Permissions Password", owner, setOwner, undefined, same)}
          {same && <FieldError>Use a different password for permissions than for opening.</FieldError>}
          <Limits value={perms} onChange={setPerms} />
          <FieldDescription>Limits rely on the other app respecting them. Only a password to open truly locks the content.</FieldDescription>
        </>
      )}
      <Row label="Encryption"><Choice label="Encryption" value={algorithm} onChange={setAlgorithm} options={[["aes256", "AES-256, Recommended"], ["aes128", "AES-128, for Older Apps"]]} /></Row>
      <Check label="Hide Title and Keywords Too" checked={hideMetadata} onChange={setHideMetadata} />
    </>
  )
  return {
    ui, ok,
    load(p: Permissions, limited: boolean, opens: boolean) {
      setHad(opens)
      setPerms(p)
      setLimit(limited)
    },
    value: { open_password: open || (had && drop ? "" : undefined), owner_password: limit ? owner : undefined, permissions: limit ? perms : EVERYTHING, algorithm, encrypt_metadata: hideMetadata },
  }
}
