/** Opening, saving, refreshing and editing documents. */
import { createElement } from "react"
import { toast } from "sonner"
import { JobNotice } from "@/components/job-notice"
import { call, CommandError, host } from "./host"
import { activeTab, defaultPrefs, get, makeTab, patchTab, set, tabById, type AskState, type Prefs, type Tab } from "./store"
import { dropRenders } from "@/viewer/render-queue"
import { startSearch } from "./search"
import type { Annot, DocState, Field, Geometry, NewAnnot, RecentFile } from "./types"

export const PDF = [{ name: "PDF Documents", extensions: ["pdf"] }]
export const IMAGES = [{ name: "Images", extensions: ["png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif", "webp"] }]

/** What can be opened: images become pages. */
export const OPENABLE = [{ name: "PDF Documents and Images", extensions: ["pdf", ...IMAGES[0].extensions] }]

/** Runs something the user asked for; failures become a toast. Undefined means it failed. */
export async function attempt<T>(f: () => Promise<T>): Promise<T | undefined> {
  try {
    return await f()
  } catch (e) {
    if (e instanceof CommandError && e.code === "cancelled") return
    toast.error(e instanceof Error ? e.message : String(e))
  }
}

let queue: Promise<unknown> = Promise.resolve()
/** Asks the user something. Questions wait for each other instead of replacing one another. */
export function ask<T>(make: (resolve: (v: T) => void) => AskState): Promise<T> {
  const mine = queue.then(() => new Promise<T>((resolve) => set({ ask: make((v) => (set({ ask: null }), resolve(v))) })))
  queue = mine
  return mine
}
/** Runs something that may need a password, asking until it fits. Cancelling is a quiet failure. */
export async function withPassword<T>(path: string, run: (password?: string) => Promise<T>): Promise<T> {
  let password: string | undefined
  for (;;) {
    try {
      return await run(password)
    } catch (e) {
      const code = e instanceof CommandError ? e.code : ""
      if (code !== "password_required" && code !== "bad_password") throw e
      const pw = await ask<string | null>((resolve) => ({ kind: "password", path, wrong: code === "bad_password", resolve }))
      if (pw == null) throw new CommandError("cancelled", "Cancelled")
      password = pw
    }
  }
}

/** Looks at a file that is about to be used, asking for its password now rather than when all is chosen. */
export const probe = (path: string) => attempt(() => withPassword(path, async (password) => ({ password, ...(await call<{ page_count: number }>("doc.probe", { path, password })) })))

/** Changes under way and the document each belongs to. */
const running = new Map<Promise<unknown>, number>()
const pause = (ms: number) => new Promise<void>((r) => setTimeout(r, ms))
/** Work that is held back for a moment, such as a nudge that may be followed by another. */
const held: (() => Promise<unknown>)[] = []
export const beforeSettling = (finish: () => Promise<unknown>) => void held.push(finish)
/** Stores text that is still being typed and waits for changes under way. */
export async function settle(ms = 15_000) {
  const el = document.activeElement
  if (el instanceof HTMLElement && el.matches("input[data-interactive], textarea[data-interactive]")) el.blur()
  // Something stuck must not hold up everything after it, least of all closing the window.
  const patience = pause(ms)
  await Promise.race([Promise.all(held.map((finish) => finish())), patience])
  if (!running.size) return
  let late = false
  void patience.then(() => (late = true))
  while (running.size && !late) await Promise.race([Promise.allSettled([...running.keys()]), patience])
}

export async function loadPrefs() {
  const saved = await call<Partial<Prefs>>("settings.get")
  // These panels replace the page, which is not how a document should greet anyone.
  if (saved.right === "pages" || saved.right === "compare") saved.right = null
  // Older versions rounded the size of a point.
  if (saved.measure?.scale === 0.352778) saved.measure.scale = defaultPrefs.measure.scale
  // Older versions kept an address only once one had been used.
  const { timestamp_url } = saved as { timestamp_url?: string }
  set({ prefs: { ...defaultPrefs, ...(timestamp_url && { timestamp_server: timestamp_url }), ...saved, colors: { ...defaultPrefs.colors, ...saved.colors } } })
  await refreshRecent()
}
export function setPrefs(patch: Partial<Prefs>) {
  set((s) => ({ prefs: { ...s.prefs, ...patch } }))
  void attempt(() => call("settings.set", patch))
}
/** Keeps Feiye off the internet, or lets it back on. Shown only once the engine has done it. */
export async function setLockdown(lockdown: boolean) {
  if (!lockdown && !(await confirm("Turn Off Lockdown?", "Feiye can then go online for updates, timestamps and links you open.", "Turn Off"))) return
  if (!(await attempt(() => call<Partial<Prefs>>("settings.set", { lockdown })))) return
  set((s) => ({ prefs: { ...s.prefs, lockdown } }))
  if (!lockdown) return void toast.success("Lockdown is off")
  // An update that is waiting cannot be installed now.
  toast.dismiss("update")
  toast.success("Lockdown is on", { description: "Feiye makes no connections to the internet." })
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
/** Opens a file in a tab of its own without going there. Gives the tab's number. */
export const openBehind = (path: string) => openOne(path, false)
async function openOne(path: string, front = true) {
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
/** Shows a session the engine just created (merge, new, from images…). */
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
  // Another request for the same file may have finished first.
  if (known()) return go()
  set((s) => ({ tabs: [...s.tabs, makeTab(doc, sizes, prefs, page)], ...(front && { active: doc.id, tool: "select" }) }))
  void loadDetails(doc.id)
  loadFacts(doc.id)
}
/** Looked for in the background, once changes have come to rest. */
let looking: ReturnType<typeof setTimeout>
function loadFacts(id: number) {
  clearTimeout(looking)
  looking = setTimeout(async () => {
    const revision = tabById(id)?.doc.revision
    const facts = revision !== undefined && (await call<Tab["facts"]>("doc.facts", { doc: id }).catch(() => null))
    if (facts) patchTab(id, (t) => (t.doc.revision === revision ? { facts } : {}))
  }, 300)
}

/** Second stage after first paint: exact boxes, comments and fields. */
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
      // A damaged file may not describe every page it can still show.
      ...(geometry?.length === t.geometry.length && { geometry, exact: true }),
      labels: labels.length === t.geometry.length && labels.some((l, i) => l !== String(i + 1)) ? labels : null,
      annots: annots ?? [],
      fields: fields ?? [],
      selected: t.selected.filter((s) => annots?.some((a) => a.id === s) || fields?.some((f) => s === `field:${f.id}`)),
    }
  })
}

/** Re-reads everything a change may have touched. `shapes` is false when pages kept their size and turn. */
export async function refresh(id: number, state?: DocState, shapes = true) {
  const doc = state ?? (await call<DocState>("doc.state", { doc: id }))
  // With two changes in a row, the answer to the first may come last.
  const late = () => (tabById(id)?.doc.revision ?? Infinity) > doc.revision
  if (late()) return
  const pagesChanged = tabById(id)!.doc.page_count !== doc.page_count
  // A turned page is shown together with its new shape, never drawn into the old one.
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

/** Drawn or typed on the page. Everything else can be waited for. */
const ON_PAGE = /^(annot|form|content|link|redact)\./
/** Runs a command that changes the active document, then refreshes it. */
export async function change<T = void>(command: string, args: Record<string, unknown> = {}): Promise<T | undefined> {
  const t = activeTab()
  if (!t) return
  const mine = attempt(async () => {
    const out = await work<T>(command, { doc: t.id, ...args })
    await refresh(t.id, undefined, !ON_PAGE.test(command))
    return out
  })
  running.set(mine, t.id)
  void mine.finally(() => running.delete(mine))
  if (!ON_PAGE.test(command)) return mine
  // An answer that never comes must not leave the page waiting. The change itself may well be there.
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
  // Clicking into the other pane may make another document the active one meanwhile.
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

/** Shows the document as it was after so many steps of its history. */
export async function goToStep(to: number) {
  await settle()
  const t = activeTab()
  if (t) await attempt(async () => refresh(t.id, await call<DocState>("doc.go", { doc: t.id, to })))
}

/** Documents whose marks may stay marks when saving over the same file. */
const keepMarks = new Set<number>()
/** Marked is not removed. Saying so when saving is the last good moment. False when the user backs out. */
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

/** Goes in front of any other question, which comes back when the answer is to stay. */
const askNow = <T,>(make: (resolve: (v: T) => void) => AskState) =>
  new Promise<T>((resolve) => {
    const waiting = get().ask
    set({ ask: make((v) => (set({ ask: waiting }), resolve(v))) })
  })
let leaving = false

/** Closes tabs, offering to save changes. False when the user backs out. */
export async function closeTabs(ids: number[]): Promise<boolean> {
  // Already being asked: the answer decides.
  if (leaving) return false
  leaving = true
  try {
    return await leave(ids)
  } finally {
    leaving = false
  }
}
/** Stops work that would go on unseen or be cut off halfway. False when they should finish. */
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
    // Neither may keep a tab or the window open.
    const tidy = async () => {
      if (t.doc.path) await call("recent.update", { path: t.doc.path, page: t.view.page }).catch(() => {})
      await call("doc.close", { doc: id }).catch(() => {})
    }
    await Promise.race([tidy(), pause(2000)])
    dropRenders(id)
    set((s) => {
      const i = s.tabs.findIndex((x) => x.id === id)
      const tabs = s.tabs.filter((x) => x.id !== id)
      // With two panes, the one that remains takes the whole space.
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
/** What is over sooner is not worth a message. */
const SOON = 400
/** Runs a command and shows how far it is as soon as it takes a moment. */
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
/** A long command the user can go on working beside, and cancel. Without `notice` its dialog shows how far it is. */
export const runJob = <T,>(label: string, command: string, args: Record<string, unknown>, notice = true) => attempt(() => track<T>(label, command, args, false, notice))
/** Usually over at once, but not in every document. */
const NAMES: Record<string, string> = {
  "access.check": "Checking Accessibility",
  "annot.flatten": "Flattening",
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
  "redact.apply": "Applying Redactions",
  "redact.find": "Looking for Matches",
  "sanitize.apply": "Removing Metadata",
  "sign.apply": "Signing",
  "sign.list": "Checking Signatures",
  "sign.timestamp": "Adding a Timestamp",
}
export const work = <T = void,>(command: string, args: Record<string, unknown>) => (NAMES[command] ? track<T>(NAMES[command], command, args, true) : call<T>(command, args))
export function watchJobs() {
  host.on("job", (p: { id: string; done: number; total: number }) =>
    set((s) => ({ jobs: s.jobs.map((j) => (j.id === p.id ? { ...j, ...p } : j)) })),
  )
}
