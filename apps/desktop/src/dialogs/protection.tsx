/** Everything there is to choose about password protection. Used by Password protection, PDF export and batches. */
import { Eye, EyeOff, WandSparkles } from "lucide-react"
import { useState } from "react"
import { Check, Choice, Row } from "@/components/parts"
import { FieldDescription, FieldError } from "@/components/ui/field"
import { InputGroup, InputGroupAddon, InputGroupButton, InputGroupInput } from "@/components/ui/input-group"

export interface Permissions {
  print: "none" | "low" | "high"
  change: "none" | "assemble" | "fill" | "comment" | "any"
  copy: boolean
  accessibility: boolean
}
const EVERYTHING: Permissions = { print: "high", change: "any", copy: true, accessibility: true }

/** Four groups of five from an alphabet without look-alikes: about 98 bits. */
function strongPassword() {
  const letters = "abcdefghjkmnpqrstuvwxyz23456789"
  const pick = () => {
    for (;;) {
      const [b] = crypto.getRandomValues(new Uint8Array(1))
      if (b < 248) return letters[b % letters.length]
    }
  }
  return Array.from({ length: 4 }, () => Array.from({ length: 5 }, pick).join("")).join("-")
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
  /** The document already needs a password to open. */
  const [had, setHad] = useState(false)
  const [drop, setDrop] = useState(false)

  const mismatch = !shown && !!again && open !== again
  const same = limit && !!open && owner === open
  const ok = ((!!open && (shown || open === again)) || (!open && limit && (!had || drop))) && (!limit || !!owner) && !same
  const secret = (label: string, value: string, change: (v: string) => void, extra?: React.ReactNode, invalid?: boolean) => (
    <Row label={label}>
      <InputGroup>
        <InputGroupInput type={shown ? "text" : "password"} aria-label={label} aria-invalid={invalid} autoComplete="new-password" value={value} onChange={(e) => change(e.target.value)} />
        {extra}
      </InputGroup>
    </Row>
  )
  const ui = (
    <>
      {secret("Password to Open", open, setOpen, (
        <InputGroupAddon align="inline-end">
          <InputGroupButton size="icon-xs" aria-label="Suggest a Strong Password" title="Suggest a Strong Password" onClick={() => (setOpen(strongPassword()), setShown(true))}><WandSparkles /></InputGroupButton>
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
          <Row label="Printing"><Choice label="Printing" value={perms.print} onChange={(print) => setPerms({ ...perms, print })} options={[["high", "Allowed"], ["low", "Low Resolution Only"], ["none", "Not Allowed"]]} /></Row>
          <Row label="Changes"><Choice label="Changes" value={perms.change} onChange={(change) => setPerms({ ...perms, change })} options={[["any", "Anything Except Extracting"], ["comment", "Comments and Form Filling"], ["fill", "Form Filling and Signing"], ["assemble", "Page Organizing"], ["none", "None"]]} /></Row>
          <Check label="Allow Copying Text and Images" checked={perms.copy} onChange={(copy) => setPerms({ ...perms, copy })} />
          <Check label="Allow Screen Readers" checked={perms.accessibility} onChange={(accessibility) => setPerms({ ...perms, accessibility })} />
          <FieldDescription>Limits rely on the other app respecting them. Only a password to open truly locks the content.</FieldDescription>
        </>
      )}
      <Row label="Encryption"><Choice label="Encryption" value={algorithm} onChange={setAlgorithm} options={[["aes256", "AES-256, Recommended"], ["aes128", "AES-128, for Older Apps"]]} /></Row>
      <Check label="Hide Title and Keywords Too" checked={hideMetadata} onChange={setHideMetadata} />
    </>
  )
  return {
    ui, ok,
    /** Starts from what a document already has. */
    load(p: Permissions, limited: boolean, opens: boolean) {
      setHad(opens)
      setPerms(p)
      setLimit(limited)
    },
    value: { open_password: open || (had && drop ? "" : undefined), owner_password: limit ? owner : undefined, permissions: limit ? perms : EVERYTHING, algorithm, encrypt_metadata: hideMetadata },
  }
}
