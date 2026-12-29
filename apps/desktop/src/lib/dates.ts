const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]
const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]

/** The date format of this PC. The others are written with letters, as Word does. */
const SYSTEM = "system"
const FORMATS: [string, string[]][] = [
  ["Month First, in Words", ["MMMM d, yyyy", "MMMM do, yyyy", "MMM d, yyyy", "MMM. d, yyyy", "dddd, MMMM d, yyyy"]],
  ["Day First, in Words", ["d MMMM yyyy", "dd MMMM yyyy", "do MMMM yyyy", "d MMM yyyy", "dd MMM yyyy", "d-MMM-yy", "dd-MMM-yyyy", "ddMMMyyyy", "dddd, d MMMM yyyy"]],
  ["Month First, in Numbers", ["MM/dd/yyyy", "M/d/yyyy", "M/d/yy", "MM-dd-yyyy"]],
  ["Day First, in Numbers", ["dd/MM/yyyy", "d/M/yyyy", "dd/MM/yy", "dd.MM.yyyy", "d. M. yyyy", "dd-MM-yyyy"]],
  ["Year First", ["yyyy-MM-dd", "yyyy/MM/dd", "yyyyMMdd", "yyyy MMMM d"]],
  ["Month and Year", ["MMMM yyyy", "MMM-yy"]],
]

const nth = (d: number) => `${d}${(d % 100 > 10 && d % 100 < 14 ? "" : ["", "st", "nd", "rd"][d % 10]) || "th"}`
export function writeDate(d: Date, format: string) {
  if (format === SYSTEM) return d.toLocaleDateString()
  const [year, month, day] = [d.getFullYear(), d.getMonth(), d.getDate()]
  const part: Record<string, () => string> = {
    dddd: () => DAYS[d.getDay()], do: () => nth(day), dd: () => String(day).padStart(2, "0"), d: () => String(day),
    MMMM: () => MONTHS[month], MMM: () => MONTHS[month].slice(0, 3), MM: () => String(month + 1).padStart(2, "0"), M: () => String(month + 1),
    yyyy: () => String(year).padStart(4, "0"), yy: () => String(year % 100).padStart(2, "0"),
  }
  const text = format.replace(/dddd|do|dd|d|MMMM|MMM|MM|M|yyyy|yy/g, (t) => part[t]())
  // May is already its full name, so it is not abbreviated. Military dates are in capitals.
  return format === "ddMMMyyyy" ? text.toUpperCase() : text.replace("May. ", "May ")
}
/** Every format, shown with the same day so that they can be told apart. */
export const DATE_FORMATS: [string, [string, string][]][] = [
  ["This PC", [[SYSTEM, "Same as Windows"]]],
  ...FORMATS.map(([title, list]): [string, [string, string][]] => [title, list.map((f) => [f, writeDate(new Date(2001, 11, 3), f)])]),
]

function dayFirst(format: string) {
  if (format !== SYSTEM) return format.search(/d/) < format.search(/M/) && !format.startsWith("dddd, M")
  const parts = new Intl.DateTimeFormat().formatToParts(new Date()).map((p) => p.type)
  return parts.indexOf("day") < parts.indexOf("month")
}
/** Reads a typed date. Where only the order tells the day from the month, it is that of the format. */
export function readDate(text: string, format: string): Date | null {
  const whole = /^\s*(\d{4})(\d\d)(\d\d)\s*$/.exec(text)
  const words = text.toLowerCase().match(/[a-z]+/g) ?? []
  const named = words.map((w) => (w.length < 3 ? -1 : MONTHS.findIndex((m) => m.toLowerCase().startsWith(w === "sept" ? "sep" : w)))).find((m) => m >= 0)
  const numbers = whole ? whole.slice(1) : (text.match(/\d+/g) ?? [])
  const yearFirst = numbers[0]?.length === 4
  let year: string | undefined, month: number, day: number
  if (named !== undefined) {
    const list = [...numbers]
    if (list.length > 2) return null
    const alone = list.length === 1 && list[0].length > 2
    year = yearFirst ? list.shift() : alone ? list.pop() : list[1]
    ;[month, day] = [named, +(list[0] ?? 1)]
  } else {
    if (numbers.length < 2 || numbers.length > 3) return null
    const [a, b] = (yearFirst ? numbers.slice(1) : numbers).map(Number)
    year = yearFirst ? numbers[0] : numbers[2]
    if (b === undefined) return null
    const swap = !yearFirst && (a > 12 || (b <= 12 && dayFirst(format)))
    ;[month, day] = swap ? [b - 1, a] : [a - 1, b]
  }
  const now = new Date().getFullYear()
  let y = year === undefined ? now : +year
  if (year !== undefined && year.length <= 2) y += Math.floor(now / 100) * 100 - (y + Math.floor(now / 100) * 100 > now + 30 ? 100 : 0)
  const d = new Date(2000, month, day)
  d.setFullYear(y, month, day)
  return y > 0 && y < 10000 && d.getMonth() === month && d.getDate() === day ? d : null
}
