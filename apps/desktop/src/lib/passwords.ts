export interface PasswordStyle {
  length: number
  upper: boolean
  lower: boolean
  numbers: boolean
  symbols: boolean
  clear: boolean
}
export const KINDS = [["upper", "Uppercase (A-Z)"], ["lower", "Lowercase (a-z)"], ["numbers", "Numbers (0-9)"], ["symbols", "Symbols (!@#$%^&*)"]] as const
export const LONGEST = 64
const SHORTEST = 12
const STRONG_BITS = 64
const CHARACTERS = { upper: "ABCDEFGHIJKLMNOPQRSTUVWXYZ", lower: "abcdefghijklmnopqrstuvwxyz", numbers: "0123456789", symbols: "!@#$%^&*" }

const sets = (s: PasswordStyle) => KINDS.filter(([k]) => s[k]).map(([k]) => (s.clear ? CHARACTERS[k].replace(/[Il1O0]/g, "") : CHARACTERS[k]))
/** Fewer kinds of characters need a longer password to be as hard to guess. */
export const shortest = (s: PasswordStyle) => Math.max(SHORTEST, Math.ceil(STRONG_BITS / Math.log2(sets(s).join("").length)))

/** A number below `n`, each one as likely as the others. */
function below(n: number) {
  const fair = 256 - (256 % n)
  for (;;) {
    const [b] = crypto.getRandomValues(new Uint8Array(1))
    if (b < fair) return b % n
  }
}
/** Starts over until every chosen kind is in it, which keeps all such passwords equally likely. */
export function makePassword(s: PasswordStyle, longest = LONGEST) {
  const kinds = sets(s)
  const all = kinds.join("")
  const length = Math.min(Math.max(s.length, shortest(s)), longest)
  for (;;) {
    const made = Array.from({ length }, () => all[below(all.length)]).join("")
    if (kinds.every((k) => [...made].some((c) => k.includes(c)))) return made
  }
}
