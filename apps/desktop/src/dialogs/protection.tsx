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
      {secret("Password to open", open, setOpen, (
        <InputGroupAddon align="inline-end">
          <InputGroupButton size="icon-xs" aria-label="Suggest a strong password" title="Suggest a strong password" onClick={() => (setOpen(strongPassword()), setShown(true))}><WandSparkles /></InputGroupButton>
          <InputGroupButton size="icon-xs" aria-label={shown ? "Hide passwords" : "Show passwords"} title={shown ? "Hide passwords" : "Show passwords"} onClick={() => setShown(!shown)}>{shown ? <EyeOff /> : <Eye />}</InputGroupButton>
        </InputGroupAddon>
      ))}
      {open && !shown && secret("Repeat it", again, setAgain, undefined, mismatch)}
      {mismatch ? <FieldError>The passwords are different.</FieldError>
        : open && <FieldDescription>{open.length >= 12 ? "There is no way to recover a forgotten password." : "Longer is safer: use at least 12 characters. There is no way to recover it."}</FieldDescription>}
      {had && !open && (
        <>
          <FieldDescription>This document has a password to open. Type it again to keep it, or a new one to change it.</FieldDescription>
          <Check label="Let anyone open it from now on" checked={drop} onChange={setDrop} />
        </>
      )}
      <Check label="Limit what others can do" checked={limit} onChange={setLimit} />
      {limit && (
        <>
          {secret("Permissions password", owner, setOwner, undefined, same)}
          {same && <FieldError>Use a different password for permissions than for opening.</FieldError>}
          <Row label="Printing"><Choice label="Printing" value={perms.print} onChange={(print) => setPerms({ ...perms, print })} options={[["high", "Allowed"], ["low", "Low resolution only"], ["none", "Not allowed"]]} /></Row>
          <Row label="Changes"><Choice label="Changes" value={perms.change} onChange={(change) => setPerms({ ...perms, change })} options={[["any", "Anything except extracting"], ["comment", "Comments and form filling"], ["fill", "Form filling and signing"], ["assemble", "Page organizing"], ["none", "None"]]} /></Row>
          <Check label="Allow copying text and images" checked={perms.copy} onChange={(copy) => setPerms({ ...perms, copy })} />
          <Check label="Allow screen readers" checked={perms.accessibility} onChange={(accessibility) => setPerms({ ...perms, accessibility })} />
          <FieldDescription>Limits rely on the other app respecting them. Only a password to open truly locks the content.</FieldDescription>
        </>
      )}
      <Row label="Encryption"><Choice label="Encryption" value={algorithm} onChange={setAlgorithm} options={[["aes256", "AES-256, recommended"], ["aes128", "AES-128, for older apps"]]} /></Row>
      <Check label="Hide title and keywords too" checked={hideMetadata} onChange={setHideMetadata} />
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
