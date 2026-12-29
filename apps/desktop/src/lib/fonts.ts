import { useEffect, useState } from "react"
import { call, host } from "./host"
import type { Font } from "./types"

interface Typeface {
  name: string
  bundled: boolean
  bold: boolean
  italic: boolean
}
export const GENERIC: Record<string, [string, string]> = {
  sans: ["Sans Serif", "Arial, Helvetica, sans-serif"],
  serif: ["Serif", "'Times New Roman', Times, serif"],
  mono: ["Monospace", "'Courier New', monospace"],
}

let list: Promise<Typeface[]> | undefined
let known: Typeface[] = []
const typefaces = () => (list ??= call<Typeface[]>("font.list").then((l) => (known = l), () => ((list = undefined), [])))
export function useTypefaces() {
  const [all, setAll] = useState(known)
  useEffect(() => void typefaces().then(setAll), [])
  return all
}
/** The styles a family comes in. A family that is not known counts as complete. */
export const stylesOf = (all: Typeface[], family: string) => all.find((t) => t.name === family) ?? { bold: true, italic: true }

const loading = new Set<string>()
function load({ family: name, bold, italic }: Font) {
  const key = `${name} ${bold} ${italic}`
  if (loading.has(key)) return
  loading.add(key)
  void host.bytes("font.file", { name, bold, italic })
    .then((b) => new FontFace(`Feiye ${name}`, b, { weight: bold ? "700" : "400", style: italic ? "italic" : "normal" }).load())
    .then((f) => document.fonts.add(f), () => loading.delete(key))
}
/** The look of a font on the screen. The fonts that come with Feiye are fetched the first time they are used. */
export function cssFont(all: Typeface[], font?: Font | null): React.CSSProperties {
  const f = font ?? { family: "sans", bold: false, italic: false }
  const face = all.find((t) => t.name === f.family)
  const look = { ...f, bold: f.bold && face?.bold !== false, italic: f.italic && face?.italic !== false }
  if (face?.bundled) load(look)
  return {
    fontFamily: GENERIC[f.family]?.[1] ?? `${JSON.stringify(face?.bundled ? `Feiye ${f.family}` : f.family)}, ${GENERIC.sans[1]}`,
    fontWeight: look.bold ? 700 : 400,
    fontStyle: look.italic ? "italic" : "normal",
    fontOpticalSizing: "none",
  }
}
