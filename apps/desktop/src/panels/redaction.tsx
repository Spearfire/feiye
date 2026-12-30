import { useEffect, useState } from "react"
import { Check, Choice, Row, TextInput } from "@/components/parts"
import { attempt } from "@/lib/docs"
import { call } from "@/lib/host"
import type { Code, Prefs, Wanted } from "@/lib/store"
import { styleFor } from "@/lib/store"
import { SearchToggles } from "./search"

const FOIA = [
  ["(b)(1)", "Classified Information"], ["(b)(2)", "Internal Personnel Rules"], ["(b)(3)", "Exempt by Another Law"], ["(b)(4)", "Trade Secrets"],
  ["(b)(5)", "Internal Deliberation"], ["(b)(6)", "Personal Privacy"], ["(b)(7)(A)", "Open Investigation"], ["(b)(7)(B)", "Fair Trial"],
  ["(b)(7)(C)", "Privacy in Law Enforcement"], ["(b)(7)(D)", "Confidential Source"], ["(b)(7)(E)", "Investigation Techniques"], ["(b)(7)(F)", "Personal Safety"],
  ["(b)(8)", "Bank Supervision"], ["(b)(9)", "Wells and Geology"],
] as const
const PRIVACY = [
  ["(d)(5)", "Prepared for a Lawsuit"], ["(j)(1)", "CIA Records"], ["(j)(2)", "Criminal Law Enforcement"], ["(k)(1)", "Classified Information"], ["(k)(2)", "Law Enforcement Material"],
  ["(k)(3)", "Protective Services"], ["(k)(4)", "Statistical Records"], ["(k)(5)", "Background Check Sources"], ["(k)(6)", "Testing Material"], ["(k)(7)", "Military Promotion Sources"],
] as const
const SETS = { foia: FOIA, privacy: PRIVACY }

export const codeOf = (text: string): Code => {
  const set = (["foia", "privacy"] as const).find((s) => SETS[s].some(([c]) => c === text))
  return { set: set ?? (text ? "own" : "none"), text }
}
const dark = (hex: string) => [1, 3, 5].reduce((sum, at, i) => sum + parseInt(hex.slice(at, at + 2), 16) * [0.299, 0.587, 0.114][i], 0) < 140
export function redactLook(prefs: Prefs, { text } = prefs.redact_code) {
  const { color, fill } = styleFor(prefs, "redact")
  return { color, fill, ...(text.trim() && { overlay_text: text.trim(), align: "center" as const, text_color: !fill || dark(fill) ? "#ffffff" : "#000000" }) }
}

export function CodeFields({ value, onChange }: { value: Code; onChange: (c: Code) => void }) {
  const codes = value.set === "foia" || value.set === "privacy" ? SETS[value.set] : null
  return (
    <>
      <Row label="Text on the Box"><Choice label="Text on the Box" value={value.set} onChange={(set) => onChange({ set, text: set === "foia" || set === "privacy" ? SETS[set][0][0] : "" })}
        options={[["none", "None"], ["foia", "FOIA Code"], ["privacy", "Privacy Act Code"], ["own", "Your Own Text"]]} /></Row>
      {codes && <Row label="Code"><Choice label="Code" value={value.text} onChange={(text) => onChange({ ...value, text })} options={codes.map(([c, l]) => [c, `${c} ${l}`] as const)} /></Row>}
      {value.set === "own" && <Row label="Text"><OwnText key={value.text} value={value.text} onChange={(text) => onChange({ set: "own", text })} /></Row>}
    </>
  )
}
function OwnText({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [text, setText] = useState(value)
  const commit = () => text !== value && onChange(text)
  return <TextInput aria-label="Text" placeholder="Redacted" value={text} onChange={(e) => setText(e.target.value)} onBlur={commit} onKeyDown={(e) => {
    if (e.key !== "Enter") return
    e.preventDefault()
    commit()
  }} />
}

export const nothingWanted: Wanted = { patterns: [], words: "", how: { match_case: false, whole_word: false, regex: false } }
export const wantsAnything = (w: Wanted) => !!w.patterns.length || !!w.words.trim()
export const wantedArgs = ({ patterns, words, how }: Wanted) => ({ patterns, custom: (how.regex ? [words] : words.split(",")).map((s) => s.trim()).filter(Boolean), ...how })

export function WantedFields({ value, onChange, action }: { value: Wanted; onChange: (w: Wanted) => void; action?: React.ReactNode }) {
  const [known, setKnown] = useState<{ id: string; label: string }[]>([])
  useEffect(() => void attempt(async () => setKnown(await call("redact.patterns"))), [])
  const { patterns, words, how } = value
  return (
    <>
      <div className="grid gap-2">{known.map((p) => <Check key={p.id} label={p.label} checked={patterns.includes(p.id)} onChange={(v) => onChange({ ...value, patterns: v ? [...patterns, p.id] : patterns.filter((x) => x !== p.id) })} />)}</div>
      <TextInput placeholder={how.regex ? "Regular expression" : "Words, separated by commas"} aria-label="Words to Find" value={words} onChange={(e) => onChange({ ...value, words: e.target.value })} />
      <div className="flex gap-2">
        <SearchToggles value={how} onToggle={(k) => onChange({ ...value, how: { ...how, [k]: !how[k] } })} />
        {action}
      </div>
    </>
  )
}
