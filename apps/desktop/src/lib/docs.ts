import { createElement } from "react"
import { toast } from "sonner"
import { JobNotice } from "@/components/job-notice"
import { call, CommandError, host } from "./host"
import { activeTab, defaultPrefs, get, makeTab, patchTab, set, tabById, TOOLS, VIEWS, type AskState, type Panel, type Prefs, type Side, type Tab } from "./store"
import { dropRenders } from "@/viewer/render-queue"
import { startSearch } from "./search"
import type { Annot, DocState, Field, Geometry, NewAnnot, RecentFile } from "./types"

export const PDF = [{ name: "PDF Documents", extensions: ["pdf"] }]
export const IMAGES = [{ name: "Images", extensions: ["png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif", "webp"] }]

export const OPENABLE = [{ name: "PDF Documents and Images", extensions: ["pdf", ...IMAGES[0].extensions] }]

export async function attempt<T>(f: () => Promise<T>): Promise<T | undefined> {
  try {
    return await f()
  } catch (e) {
    if (e instanceof CommandError && e.code === "cancelled") return
    toast.error(e instanceof Error ? e.message : String(e))
  }
}

let queue: Promise<unknown> = Promise.resolve()
export function ask<T>(make: (resolve: (v: T) => void) => AskState): Promise<T> {
  const mine = queue.then(() => new Promise<T>((resolve) => set({ ask: make((v) => (set({ ask: null }), resolve(v))) })))
  queue = mine
  return mine
}
export async function withPassword<T>(path: string, run: (password?: string) => Promise<T>): Promise<T> {
  let password: string | undefined
  let note: string | undefined
  for (;;) {
    try {
      return await run(password)
    } catch (e) {
      const code = e instanceof CommandError ? e.code : ""
      if (code === "certificate_password") note = (e as Error).message
      else if (code !== "password_required" && code !== "bad_password") throw e
      const pw = await ask<string | null>((resolve) => ({ kind: "password", path, note, wrong: code === "bad_password", resolve }))
      if (pw == null) throw new CommandError("cancelled", "Cancelled")
      password = pw
    }
  }
}

export const probe = (path: string) => attempt(() => withPassword(path, async (password) => ({ password, ...(await call<{ page_count: number }>("doc.probe", { path, password })) })))

const running = new Map<Promise<unknown>, number>()
const pause = (ms: number) => new Promise<void>((r) => setTimeout(r, ms))
const held: (() => Promise<unknown>)[] = []
export const beforeSettling = (finish: () => Promise<unknown>) => void held.push(finish)
export async function settle(ms = 15_000) {
  const el = document.activeElement
  if (el instanceof HTMLElement && el.matches("input[data-interactive], textarea[data-interactive]")) el.blur()
  const patience = pause(ms)
  await Promise.race([Promise.all(held.map((finish) => finish())), patience])
  if (!running.size) return
  let late = false
  void patience.then(() => (late = true))
  while (running.size && !late) await Promise.race([Promise.allSettled([...running.keys()]), patience])
}

/** Every icon once: where it was put, or where it belongs. */
function tidySides(saved?: Partial<Prefs["sides"]>): Prefs["sides"] {
  const all: Panel[] = [...VIEWS, ...TOOLS]
  const [left, right] = [saved?.left, saved?.right].map((l) => (Array.isArray(l) ? all.filter((p) => l.includes(p)).sort((a, b) => l.indexOf(a) - l.indexOf(b)) : []))
  const sides = { left, right: right.filter((p) => !left.includes(p)) }
  const placed = [...sides.left, ...sides.right]
  for (const [side, own] of Object.entries(defaultPrefs.sides) as [Side, Panel[]][]) sides[side].push(...own.filter((p) => !placed.includes(p)))
  return sides
}
export async function loadPrefs() {
  const saved = await call<Partial<Prefs>>("settings.get")
  // Before 0.7.1 the thumbnails on the left had the name of the tool that organizes pages.
  if (!saved.sides && (saved.left as string) === "pages") saved.left = "thumbnails"
  const sides = tidySides(saved.sides)
  for (const side of ["left", "right"] as const) {
    const p = saved[side]
    if (p && (p === "pages" || p === "compare" || !sides[side].includes(p))) saved[side] = null
  }
  if (saved.measure?.scale === 0.352778) saved.measure.scale = defaultPrefs.measure.scale
  const { timestamp_url } = saved as { timestamp_url?: string }
  set({ prefs: { ...defaultPrefs, ...(timestamp_url && { timestamp_server: timestamp_url }), ...saved, sides, colors: { ...defaultPrefs.colors, ...saved.colors } } })
  await refreshRecent()
}
export function setPrefs(wanted: Partial<Prefs>) {
  const { managed } = get().prefs
  const patch = Object.fromEntries(Object.entries(wanted).filter(([k]) => !managed.includes(k as keyof Prefs)))
  set((s) => ({ prefs: { ...s.prefs, ...patch } }))
  void attempt(() => call("settings.set", patch))
}
export async function setLockdown(lockdown: boolean) {
  if (!lockdown && !(await confirm("Turn Off Lockdown?", "Feiye can then go online for updates, timestamps and links you open.", "Turn Off"))) return
  if (!(await attempt(() => call<Partial<Prefs>>("settings.set", { lockdown })))) return
  set((s) => ({ prefs: { ...s.prefs, lockdown } }))
  if (!lockdown) return void toast.success("Lockdown is off")
  toast.dismiss("update")
  toast.success("Lockdown is on", { description: "Feiye makes no connections to the internet." })
}
export async function setPrivate(on: boolean) {
  if (on && !(await confirm("Turn On Private Mode?", "Your list of recent files is cleared. Feiye also stops keeping copies of unsaved work, so nothing can be brought back after a crash.", "Turn On"))) return
  if (!(await attempt(() => call<Partial<Prefs>>("settings.set", { private: on })))) return
  set((s) => ({ prefs: { ...s.prefs, private: on } }))
  await refreshRecent()
  toast.success(on ? "Private Mode is on" : "Private Mode is off", on ? { description: "Feiye remembers nothing about the files you open." } : undefined)
}
export async function offerDefault() {
  if (get().prefs.asked_default) return
  const { default_pdf_app } = await call<{ default_pdf_app: boolean }>("platform.info")
  const yes = !default_pdf_app && (await confirm("Open PDFs with Feiye?", "Feiye becomes your default PDF app. Windows Settings opens so you can confirm it there.", "Make Default"))
  setPrefs({ asked_default: true })
  if (yes) await attempt(() => call("platform.set_default_app"))
}
export const refreshRecent = async () => set({ recent: await call<RecentFile[]>("recent.list") })

export async function openFiles(paths?: string[]) {
  const list =
    paths ??
    (await host.pickOpen({
      title: "Open PDF",
      multiple: true,
      filters: OPENABLE,
    }))
  const images = list.filter((p) => IMAGES[0].extensions.includes(p.split(".").pop()!.toLowerCase()))
  for (const p of list) if (!images.includes(p)) await openOne(p)
  if (images.length) await adopt(attempt(() => work<DocState>("create.from_images", { paths: images })))
}
export const openBehind = (path: string) => openOne(path, false)
export async function openOne(path: string, front = true) {
  try {
    const doc = await withPassword(path, (password) => work<DocState>("doc.open", { path, password }))
    await show(doc, front)
    return doc.id
  } catch (e) {
    const code = e instanceof CommandError ? e.code : ""
    if (code === "cancelled") return
    toast.error(e instanceof Error ? e.message : String(e))
    if (code !== "not_found") return
    await call("recent.update", { path, remove: true })
    await refreshRecent()
  }
}
export async function adopt(state: Promise<DocState | undefined>) {
  const s = await state
  if (s) await show(s)
  return s
}
async function show(doc: DocState, front = true) {
  const known = () => !!tabById(doc.id)
  const go = () => void (front && set({ active: doc.id }))
  if (known()) return go()
  const sizes = await call<[number, number][]>("page.sizes", { doc: doc.id })
  const { prefs } = get()
  await refreshRecent()
  const page = prefs.restore ? (get().recent.find((r) => r.path === doc.path)?.page ?? 0) : 0
  if (known()) return go()
  set((s) => ({ tabs: [...s.tabs, makeTab(doc, sizes, prefs, page)], ...(front && { active: doc.id, tool: "select" }) }))
  void loadDetails(doc.id)
  loadFacts(doc.id)
}
let looking: ReturnType<typeof setTimeout>
function loadFacts(id: number) {
  clearTimeout(looking)
  looking = setTimeout(async () => {
    const revision = tabById(id)?.doc.revision
    const facts = revision !== undefined && (await call<Tab["facts"]>("doc.facts", { doc: id }).catch(() => null))
    if (facts) patchTab(id, (t) => (t.doc.revision === revision ? { facts } : {}))
  }, 300)
}

async function loadDetails(id: number, known?: Geometry[]) {
  const revision = tabById(id)?.doc.revision
  const [geometry, annots, fields, labels] = await Promise.all([
    known ?? attempt(() => call<Geometry[]>("page.geometry", { doc: id })),
    attempt(() => call<Annot[]>("annot.list", { doc: id })),
    attempt(() => call<Field[]>("form.list", { doc: id })),
    call<string[]>("page.labels", { doc: id }).catch(() => []),
  ])
  patchTab(id, (t) => {
    if (t.doc.revision !== revision) return {}
    return {
      ...(geometry?.length === t.geometry.length && { geometry, exact: true }),
      labels: labels.length === t.geometry.length && labels.some((l, i) => l !== String(i + 1)) ? labels : null,
      annots: annots ?? [],
      fields: fields ?? [],
      selected: t.selected.filter((s) => annots?.some((a) => a.id === s) || fields?.some((f) => s === `field:${f.id}`)),
    }
  })
}

export async function refresh(id: number, state?: DocState, shapes = true) {
  const doc = state ?? (await call<DocState>("doc.state", { doc: id }))
  const late = () => (tabById(id)?.doc.revision ?? Infinity) > doc.revision
  if (late()) return
  const pagesChanged = tabById(id)!.doc.page_count !== doc.page_count
  const boxes = shapes || pagesChanged ? await call<Geometry[]>("page.geometry", { doc: id }).catch(() => []) : []
  const exact = boxes.length === doc.page_count
  const sizes = pagesChanged && !exact ? await call<[number, number][]>("page.sizes", { doc: id }) : []
  if (late()) return
  if (pagesChanged) {
    patchTab(id, (t) => ({
      doc,
      geometry: exact ? boxes : makeTab(doc, sizes, get().prefs, 0).geometry,
      exact,
      selection: null,
      search: { ...t.search, hits: [], current: -1 },
      view: { ...t.view, page: Math.min(t.view.page, doc.page_count - 1) },
    }))
    set((s) => (s.split?.id === id ? { split: { ...s.split, view: { ...s.split.view, page: Math.min(s.split.view.page, doc.page_count - 1) } } } : {}))
  } else patchTab(id, { doc, ...(exact && { geometry: boxes, exact }) })
  if (pagesChanged && tabById(id)!.search.text) void startSearch({}, id, false)
  loadFacts(id)
  await loadDetails(id, exact ? boxes : undefined)
}

const ON_PAGE = /^(annot|form|content|link|redact)\./
/** The last answer on its way to each field, because the engine takes up commands in any order. */
const answers = new Map<string, Promise<unknown>>()
export async function change<T = void>(command: string, args: Record<string, unknown> = {}): Promise<T | undefined> {
  const t = activeTab()
  if (!t) return
  const field = command === "form.set" ? `${t.id} ${args.name}` : null
  const before = field && answers.get(field)
  const send = async () => {
    if (before) await Promise.race([before.catch(() => {}), pause(20_000)])
    return work<T>(command, { doc: t.id, ...args })
  }
  const sent = send()
  if (field) {
    const over = () => void (answers.get(field) === sent && answers.delete(field))
    answers.set(field, sent)
    sent.then(over, over)
  }
  const mine = attempt(async () => {
    const out = await sent
    await refresh(t.id, undefined, !ON_PAGE.test(command))
    return out
  })
  running.set(mine, t.id)
  void mine.finally(() => running.delete(mine))
  if (!ON_PAGE.test(command)) return mine
  const late = pause(20_000).then(() => {
    if (!running.delete(mine)) return undefined
    toast.warning("The last change is taking unusually long", { description: "You can go on working and save." })
    void refresh(t.id).catch(() => {})
    return undefined
  })
  return Promise.race([mine, late])
}
export async function addAnnots(annots: NewAnnot[], select = false) {
  const author = get().prefs.author
  const t = activeTab()
  const made = await change<Annot[]>("annot.add", { annots: annots.map((a) => ({ author, ...a })) })
  if (made && select && t) patchTab(t.id, { selected: made.map((a) => a.id) })
  return made
}

export async function undo(redo = false) {
  await settle()
  const t = activeTab()
  if (!t || !(redo ? t.doc.redo : t.doc.undo)) return
  await attempt(async () => refresh(t.id, await call<DocState>(redo ? "doc.redo" : "doc.undo", { doc: t.id })))
}

export async function goToStep(to: number) {
  await settle()
  const t = activeTab()
  if (t) await attempt(async () => refresh(t.id, await call<DocState>("doc.go", { doc: t.id, to })))
}

const keepMarks = new Set<number>()
async function settleRedactions(t: Tab, as: boolean): Promise<boolean> {
  const count = (t.annots ?? (await call<Annot[]>("annot.list", { doc: t.id }))).filter((a) => a.kind === "redact").length
  if (!count || (!as && keepMarks.has(t.id))) return true
  const answer = await ask<"apply" | "keep" | "cancel">((resolve) => ({ kind: "redactions", name: t.doc.name, count, resolve }))
  if (answer === "cancel") return false
  if (answer === "keep") return !!keepMarks.add(t.id)
  return !!(await attempt(async () => {
    await work("redact.apply", { doc: t.id })
    await refresh(t.id)
    return true
  }))
}

export async function save(id = get().active, as = false): Promise<boolean> {
  await settle()
  const t = id == null ? null : tabById(id)
  if (!t) return false
  if (!(await attempt(() => settleRedactions(t, as)))) return false
  let path: string | null = null
  if (as || !t.doc.path) {
    const name = t.doc.name.toLowerCase().endsWith(".pdf") ? t.doc.name : `${t.doc.name}.pdf`
    path = await host.pickSave({ title: "Save As", name: t.doc.path ?? name, filters: PDF })
    if (!path) return false
  }
  return !!(await attempt(async () => {
    const write = (force?: boolean) => work<DocState>("doc.save", { doc: t.id, path: path ?? undefined, force })
    const doc = await write().catch(async (e) => {
      if (!(e instanceof CommandError) || e.code !== "changed") throw e
      if (await confirm("Replace the Newer File?", `${e.message} Saving now removes those changes. Cancel and use Save as to keep both.`, "Replace", true)) return write(true)
      throw new CommandError("cancelled", "Cancelled")
    })
    patchTab(t.id, { doc })
    toast.success(`Saved ${doc.name}`)
    await refreshRecent()
    return true
  }))
}

const askNow = <T,>(make: (resolve: (v: T) => void) => AskState) =>
  new Promise<T>((resolve) => {
    const waiting = get().ask
    set({ ask: make((v) => (set({ ask: waiting }), resolve(v))) })
  })
let leaving = false

export async function closeTabs(ids: number[]): Promise<boolean> {
  if (leaving) return false
  leaving = true
  try {
    return await leave(ids)
  } finally {
    leaving = false
  }
}
async function stopJobs(ids: number[]): Promise<boolean> {
  const all = get().tabs.every((t) => ids.includes(t.id))
  const mine = () => get().jobs.filter((j) => !j.brief && (all || ids.includes(j.doc!)))
  if (!mine().length) return true
  const stop = await askNow<boolean>((resolve) => ({ kind: "confirm", title: "Stop What Is Still Running?", body: `${mine().map((j) => j.label).join(", ")}: not finished yet. Nothing half-done is kept.`, action: "Stop", danger: true, resolve }))
  if (!stop) return false
  for (const j of mine()) await Promise.race([call("job.cancel", { id: j.id }).catch(() => {}), pause(1000)])
  for (let i = 0; i < 100 && mine().length; i++) await pause(100)
  return true
}
async function leave(ids: number[]): Promise<boolean> {
  await settle(3000)
  if (!(await stopJobs(ids))) return false
  const busy = new Set(running.values())
  const dirty = ids.map(tabById).filter((t) => t && (t.doc.dirty || busy.has(t.id)))
  if (dirty.length) {
    const answer = await askNow<"save" | "discard" | "cancel">((resolve) => ({ kind: "unsaved", names: dirty.map((t) => t!.doc.name), resolve }))
    if (answer === "cancel") return false
    if (answer === "save") for (const t of dirty) if (!(await save(t!.id))) return false
  }
  for (const id of ids) {
    const t = tabById(id)
    if (!t) continue
    const tidy = async () => {
      if (t.doc.path) await call("recent.update", { path: t.doc.path, page: t.view.page }).catch(() => {})
      await call("doc.close", { doc: id }).catch(() => {})
    }
    await Promise.race([tidy(), pause(2000)])
    dropRenders(id)
    set((s) => {
      const i = s.tabs.findIndex((x) => x.id === id)
      const tabs = s.tabs.filter((x) => x.id !== id)
      if (s.split && s.active === id && s.split.id !== id)
        return { tabs: tabs.map((x) => (x.id === s.split!.id ? { ...x, view: s.split!.view } : x)), active: s.split.id, split: null }
      return { tabs, split: s.split?.id === id ? null : s.split, active: s.active === id ? (tabs[Math.min(i, tabs.length - 1)]?.id ?? null) : s.active }
    })
  }
  await Promise.race([refreshRecent().catch(() => {}), pause(1000)])
  return true
}

export const confirm = (title: string, body: string, action: string, danger = false) =>
  ask<boolean>((resolve) => ({ kind: "confirm", title, body, action, danger, resolve }))

let jobs = 0
const SOON = 400
async function track<T>(label: string, command: string, args: Record<string, unknown>, brief: boolean, notice = true): Promise<T> {
  const id = `job-${++jobs}`
  set((s) => ({ jobs: [...s.jobs, { id, doc: args.doc as number | undefined, label, done: 0, total: 0, brief }] }))
  const late = notice && setTimeout(() => toast.loading(createElement(JobNotice, { id }), { id, duration: Infinity }), SOON)
  try {
    return await call<T>(command, { ...args, job: id })
  } finally {
    if (late) clearTimeout(late)
    set((s) => ({ jobs: s.jobs.filter((j) => j.id !== id) }))
    toast.dismiss(id)
  }
}
export const runJob = <T,>(label: string, command: string, args: Record<string, unknown>, notice = true) => attempt(() => track<T>(label, command, args, false, notice))
const NAMES: Record<string, string> = {
  "access.check": "Checking Accessibility",
  "annot.flatten": "Flattening",
  "content.replace": "Replacing Text",
  "create.from_images": "Reading Images",
  "decor.background": "Adding the Background",
  "decor.bates": "Adding Bates Numbers",
  "decor.header_footer": "Adding Header and Footer",
  "decor.remove": "Removing",
  "decor.watermark": "Adding the Watermark",
  "doc.merge": "Merging",
  "doc.open": "Opening",
  "doc.revert": "Reverting",
  "doc.save": "Saving",
  "outline.contents": "Making the Contents Page",
  "outline.from_headings": "Looking for Headings",
  "page.crop": "Cropping Pages",
  "page.delete": "Deleting Pages",
  "page.duplicate": "Duplicating Pages",
  "page.extract": "Extracting Pages",
  "page.insert_file": "Inserting Pages",
  "page.move": "Moving Pages",
  "page.replace": "Replacing Pages",
  "page.resize": "Changing the Page Size",
  "page.rotate": "Rotating Pages",
  "page.split": "Splitting the Document",
  "page.straighten": "Straightening Pages",
  "redact.apply": "Applying Redactions",
  "redact.find": "Looking for Matches",
  "sanitize.apply": "Removing Metadata",
  "sign.apply": "Signing",
  "sign.list": "Checking Signatures",
  "sign.preserve": "Asking the Issuers",
  "sign.timestamp": "Adding a Timestamp",
}
export const work = <T = void,>(command: string, args: Record<string, unknown>) => (NAMES[command] ? track<T>(NAMES[command], command, args, true) : call<T>(command, args))
export function watchJobs() {
  host.on("job", (p: { id: string; done: number; total: number }) =>
    set((s) => ({ jobs: s.jobs.map((j) => (j.id === p.id ? { ...j, ...p } : j)) })),
  )
}
