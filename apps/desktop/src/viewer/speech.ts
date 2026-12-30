import { toast } from "sonner"
import { create } from "zustand"
import { activeTab, get, tabById } from "@/lib/store"
import type { PageText, Rect } from "@/lib/types"
import { reveal } from "./api"
import { loadText, ordered, rangeRects } from "./text"

type Range = [number, number]
interface Reading {
  doc: number
  page: number
  range: Range
  playing: boolean
}
export const useSpeech = create<{ now: Reading | null }>(() => ({ now: null }))
const now = () => useSpeech.getState().now

/** Only voices that speak on this PC, so that no text ever leaves it. */
export const voices = () => speechSynthesis.getVoices().filter((v) => v.localService)
async function voice() {
  if (!voices().length) {
    await new Promise<void>((done) => {
      speechSynthesis.addEventListener("voiceschanged", () => done(), { once: true })
      setTimeout(done, 1500)
    })
  }
  const all = voices()
  return all.find((v) => v.voiceURI === get().prefs.voice) ?? all.find((v) => v.default) ?? all[0]
}

const isBreak = (c: string) => c === "\r" || c === "\n"
/** Where the text of a page stops and starts again: new paragraphs, headings and items of a list. */
function blocks(t: PageText): Range[] {
  const lines: { range: Range; box: Rect | null }[] = []
  for (let i = 0; i < t.text.length; ) {
    if (isBreak(t.text[i])) {
      i++
      continue
    }
    let end = i
    while (end < t.text.length && !isBreak(t.text[end])) end++
    lines.push({ range: [i, end], box: rangeRects(t, i, end)[0] ?? null })
    i = end
  }
  const out: Range[] = []
  let last: Rect | null = null
  for (const { range, box } of lines) {
    const start = t.text.slice(...range).join("").trimStart()
    const [a, b] = [last && last[3] - last[1], box && box[3] - box[1]]
    const apart = !a || !b || Math.max(a, b) > 1.3 * Math.min(a, b) || last![1] - box![3] > 0.9 * Math.min(a, b) || box![1] > last![3]
    if (out.length && !apart && !/^([•▪◦‣–-]|\(?\w{1,3}[.)])\s/.test(start)) out.at(-1)![1] = range[1]
    else out.push([...range])
    last = box ?? last
  }
  return out
}
const parts = new Intl.Segmenter(undefined, { granularity: "sentence" })
export function sentences(t: PageText): Range[] {
  return blocks(t).flatMap(([from, to]) => {
    const at: number[] = []
    let flat = ""
    for (let i = from; i < to; i++) {
      const c = isBreak(t.text[i]) ? " " : t.text[i]
      for (let k = 0; k < c.length; k++) at.push(i)
      flat += c
    }
    return [...parts.segment(flat)]
      .filter((s) => /[\p{L}\p{N}]/u.test(s.segment))
      .map((s): Range => [at[s.index], at[s.index + s.segment.trimEnd().length - 1] + 1])
  })
}
/** Words that a line break cut in two are put together again. */
export const spoken = (t: PageText, [from, to]: Range) =>
  t.text.slice(from, to).join("").replace(/(\p{L})[-\u00ad\u0002\ufffe]\s*[\r\n]+\s*(\p{Ll})/gu, "$1$2").replace(/\s+/g, " ").trim()

let turn = 0
function say(words: string, v: SpeechSynthesisVoice) {
  return new Promise<boolean>((done) => {
    const u = new SpeechSynthesisUtterance(words)
    u.voice = v
    u.lang = v.lang
    u.rate = get().prefs.voice_speed
    u.onend = () => done(true)
    u.onerror = () => done(false)
    speechSynthesis.speak(u)
  })
}
async function start(doc: number, page: number, from: number) {
  const mine = ++turn
  speechSynthesis.cancel()
  const v = await voice()
  if (turn !== mine) return
  if (!v) {
    useSpeech.setState({ now: null })
    return void toast.error("Windows has no voice to read with", { description: "You can add one in the Windows settings, under Time & language, Speech." })
  }
  let read = !!now()
  for (let p = page; ; p++) {
    const t = tabById(doc)
    if (!t || p >= t.doc.page_count) break
    const text = await loadText(doc, t.doc.revision, p)
    if (turn !== mine) return
    for (const range of sentences(text).filter((s) => s[1] > (p === page ? from : 0))) {
      if (!tabById(doc)) return stopReading()
      read = true
      useSpeech.setState({ now: { doc, page: p, range, playing: true } })
      const [first] = rangeRects(text, ...range)
      if (first && get().active === doc) reveal(p, first)
      const ok = await say(spoken(text, range), v)
      if (turn !== mine) return
      if (!ok) {
        stopReading()
        return void toast.error("The voice stopped working", { description: "Try another voice." })
      }
    }
  }
  stopReading()
  if (!read) toast.info("There is no text to read here", { description: "For a scan, recognize its text first. You find that in the Document menu." })
}

export function stopReading() {
  turn++
  speechSynthesis.cancel()
  useSpeech.setState({ now: null })
}
export function readAloud() {
  if (now()) return stopReading()
  const t = activeTab()
  if (!t) return
  const [page, from] = t.selection ? ordered(t.selection)[0] : [t.view.page, 0]
  void start(t.id, page, from)
}
export function pauseReading() {
  const at = now()
  if (!at) return
  if (!at.playing) return void start(at.doc, at.page, at.range[0])
  turn++
  speechSynthesis.cancel()
  useSpeech.setState({ now: { ...at, playing: false } })
}
/** Goes on from the sentence it is at, with the voice and speed that are set now. */
export const sayAgain = () => {
  const at = now()
  if (at?.playing) void start(at.doc, at.page, at.range[0])
}
export async function skipSentence(dir: 1 | -1) {
  const at = now()
  const t = at && tabById(at.doc)
  if (!t) return
  if (dir > 0) return start(at.doc, at.page, at.range[1])
  for (let p = at.page; p >= 0; p--) {
    const before = sentences(await loadText(at.doc, t.doc.revision, p)).findLast((s) => p < at.page || s[1] <= at.range[0])
    if (before) return start(at.doc, p, before[0])
  }
  return start(at.doc, at.page, at.range[0])
}
