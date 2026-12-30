import type { Field } from "./types"

/** What somebody has saved about themselves, in the order it is listed. */
export const DETAILS = [
  ["name", "Full Name"], ["first", "First Name"], ["middle", "Middle Name"], ["last", "Last Name"], ["company", "Company"], ["job", "Job Title"], ["email", "Email"], ["phone", "Phone"],
  ["street", "Street Address"], ["street2", "Apartment or Suite"], ["city", "City"], ["state", "State or Province"], ["zip", "ZIP or Postal Code"], ["country", "Country"],
] as const
type Key = (typeof DETAILS)[number][0]
export type Details = Partial<Record<Key, string>>

const COMPANY = /^(company|employer|organi[sz]ation|business)( name)?$/
/** Words that say a field is about somebody or something else. */
const OTHERS = /\b(spouse|partner|husband|wife|child|children|dependent|emergency|employer|supervisor|manager|witness|reference|referred|landlord|doctor|physician|school|bank|account|card|beneficiary|parent|guardian|father|mother|maiden|previous|former|agent|attorney|preparer|user|file|recipient|seller|buyer|contact person)\b/
const RULES: [Key, RegExp][] = [
  ["email", /\be ?mail\b/],
  ["phone", /\b(phone|telephone|tel|mobile|cell)\b/],
  ["zip", /\b(zip|postcode|(postal|post) code)\b/],
  ["first", /\b(first|given) ?name\b|\bforename\b|^first$/],
  ["middle", /\bmiddle\b|^(mi|m i)$/],
  ["last", /\b(last|family) ?name\b|\bsurname\b|^last$/],
  ["job", /\b(job|position) title\b|\boccupation\b/],
  ["street2", /\b(address|street|line) (line )?2\b|\b(apt|apartment|suite)\b/],
  ["street", /\b(street|address)\b/],
  ["city", /^(city|town)\b/],
  ["state", /^(state|province)\b/],
  ["country", /^country\b/],
  ["name", /^(your |full |legal |print |printed |applicant |applicant s |employee |customer |client |member |patient )*name( (as shown|please print|print|first|last|of applicant|of employee)\b.*)?$/],
]

const words = (s: string) => s.replace(/\[\d+\]/g, " ").replace(/([a-z])([A-Z0-9])/g, "$1 $2").replace(/[^\p{L}\p{N}]+/gu, " ").trim().toLowerCase()

function about(text: string): Key | null {
  if (COMPANY.test(text)) return "company"
  return OTHERS.test(text) ? null : (RULES.find(([, r]) => r.test(text.replace(/ \d+$/, (n) => (n === " 2" && /address|street|line/.test(text) ? n : ""))))?.[0] ?? null)
}

/** The saved details with what follows from them: a full name from its parts, and the other way round. */
export function complete(d: Details): Details {
  const parts = (d.name ?? "").trim().split(/\s+/).filter(Boolean)
  return {
    ...(parts.length > 1 && { first: parts[0], last: parts.at(-1) }),
    ...([d.first, d.last].some(Boolean) && { name: [d.first, d.middle, d.last].filter(Boolean).join(" ") }),
    ...Object.fromEntries(Object.entries(d).filter(([, v]) => v)),
  }
}

function fitting(f: Field, key: Key, value: string): string | null {
  if (f.kind === "combo") {
    const same = (s: string) => s.trim().toLowerCase() === value.toLowerCase()
    return f.options.find((o) => same(o.label) || same(o.value))?.value ?? null
  }
  const short = { phone: value.replace(/\D/g, ""), zip: value.split("-")[0], middle: value[0] }[key as string]
  return [value, short].find((v) => v && (!f.max_len || v.length <= f.max_len)) ?? null
}

/** Which empty fields of a form the saved details belong in. */
export function matchDetails(fields: Field[], saved: Details): [string, string][] {
  const mine = complete(saved)
  const open = fields.filter((f) => (f.kind === "text" || f.kind === "combo") && !f.read_only && !f.signed && !f.password && !f.calculate)
  const texts = new Map(fields.map((f) => [f, [words(f.label ?? ""), words(f.name.split(".").pop()!)]]))
  const known = new Set([...texts.values()].flat())
  const key = (f: Field) => {
    for (const text of texts.get(f)!) {
      const found = about(text)
      const [, base, n] = text.match(/^(.+) (\d+)$/) ?? []
      // A second field for the same thing is most often there for a second person.
      const second = found !== "street2" && +n > 1 && (known.has(base) || known.has(`${base} 1`))
      if (found) return second ? null : found
    }
    return null
  }
  const keys = new Map(open.map((f) => [f, key(f)]))
  const apart = [...keys.values()].some((k) => k === "city" || k === "zip")
  const seen = new Set<string>()
  return open.flatMap((f): [string, string][] => {
    const k = keys.get(f)
    if (!k || seen.has(f.name) || (Array.isArray(f.value) ? f.value.length : f.value)) return []
    seen.add(f.name)
    const place = [mine.city, [mine.state, mine.zip].filter(Boolean).join(" ")].filter(Boolean).join(", ")
    const value = k === "street" && !apart ? [mine.street, mine.street2, place].filter(Boolean).join(", ") : mine[k]
    const v = value && fitting(f, k, value)
    return v ? [[f.name, v]] : []
  })
}
