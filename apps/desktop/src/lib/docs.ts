/** Opening, saving, refreshing and editing documents. */
import { toast } from "sonner"
import { call, CommandError, host } from "./host"
import { activeTab, defaultPrefs, get, makeTab, patchTab, set, tabById, type AskState, type Prefs, type Tab } from "./store"
import { dropRenders } from "@/viewer/render-queue"
import type { Annot, DocState, Field, Geometry, NewAnnot, RecentFile } from "./types"

export const PDF = [{ name: "PDF documents", extensions: ["pdf"] }]
export const IMAGES = [{ name: "Images", extensions: ["png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif", "webp"] }]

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

/** Changes under way and the document each belongs to. */
const running = new Map<Promise<unknown>, number>()
const pause = (ms: number) => new Promise<void>((r) => setTimeout(r, ms))
/** Stores text that is still being typed and waits for changes under way. */
export async function settle(ms = 15_000) {
  const el = document.activeElement
  if (el instanceof HTMLElement && el.matches("input[data-interactive], textarea[data-interactive]")) el.blur()
  if (!running.size) return
  // Something stuck must not hold up everything after it, least of all closing the window.
  const patience = pause(ms)
  let late = false
  void patience.then(() => (late = true))
  while (running.size && !late) await Promise.race([Promise.allSettled([...running.keys()]), patience])
}

export async function loadPrefs() {
  const saved = await call<Partial<Prefs>>("settings.get")
  // These panels replace the page, which is not how a document should greet anyone.
  if (saved.right === "pages" || saved.right === "compare") saved.right = null
  set({ prefs: { ...defaultPrefs, ...saved, colors: { ...defaultPrefs.colors, ...saved.colors } } })
  await refreshRecent()
}
export function setPrefs(patch: Partial<Prefs>) {
  set((s) => ({ prefs: { ...s.prefs, ...patch } }))
  void attempt(() => call("settings.set", patch))
}
export const refreshRecent = async () => set({ recent: await call<RecentFile[]>("recent.list") })

export async function openFiles(paths?: string[]) {
  const list =
    paths ??
    (await host.pickOpen({
      title: "Open PDF",
      multiple: true,
      filters: [{ name: "PDF documents and images", extensions: ["pdf", ...IMAGES[0].extensions] }],
    }))
  const images = list.filter((p) => IMAGES[0].extensions.includes(p.split(".").pop()!.toLowerCase()))
  for (const p of list) if (!images.includes(p)) await openOne(p)
  if (images.length) await adopt(attempt(() => call<DocState>("create.from_images", { paths: images })))
}
async function openOne(path: string) {
  try {
    await show(await withPassword(path, (password) => call<DocState>("doc.open", { path, password })))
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
async function show(doc: DocState) {
  if (tabById(doc.id)) return set({ active: doc.id })
  const sizes = await call<[number, number][]>("page.sizes", { doc: doc.id })
  const { prefs } = get()
  await refreshRecent()
  const page = prefs.restore ? (get().recent.find((r) => r.path === doc.path)?.page ?? 0) : 0
  // Another request for the same file may have finished first.
  if (tabById(doc.id)) return set({ active: doc.id })
  set((s) => ({ tabs: [...s.tabs, makeTab(doc, sizes, prefs, page)], active: doc.id, tool: "select" }))
  void loadDetails(doc.id)
}

/** Second stage after first paint: exact boxes, comments and fields. */
async function loadDetails(id: number) {
  const revision = tabById(id)?.doc.revision
  const [geometry, annots, fields, labels] = await Promise.all([
    attempt(() => call<Geometry[]>("page.geometry", { doc: id })),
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

/** Re-reads everything a change may have touched. */
export async function refresh(id: number, state?: DocState) {
  const doc = state ?? (await call<DocState>("doc.state", { doc: id }))
  const before = tabById(id)
  // With two changes in a row, the answer to the first may come last.
  if (!before || before.doc.revision > doc.revision) return
  const pagesChanged = before.doc.page_count !== doc.page_count
  if (pagesChanged) {
    const sizes = await call<[number, number][]>("page.sizes", { doc: id })
    patchTab(id, (t) => ({
      doc,
      geometry: makeTab(doc, sizes, get().prefs, 0).geometry,
      exact: false,
      selection: null,
      search: { ...t.search, hits: [], current: -1 },
      view: { ...t.view, page: Math.min(t.view.page, doc.page_count - 1) },
    }))
    set((s) => (s.split?.id === id ? { split: { ...s.split, view: { ...s.split.view, page: Math.min(s.split.view.page, doc.page_count - 1) } } } : {}))
  } else patchTab(id, { doc })
  await loadDetails(id)
}

/** Runs a command that changes the active document, then refreshes it. */
export async function change<T = void>(command: string, args: Record<string, unknown> = {}): Promise<T | undefined> {
  const t = activeTab()
  if (!t) return
  const work = attempt(async () => {
    const out = await call<T>(command, { doc: t.id, ...args })
    await refresh(t.id)
    return out
  })
  running.set(work, t.id)
  void work.finally(() => running.delete(work))
  return work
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
    await call("redact.apply", { doc: t.id })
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
    path = await host.pickSave({ title: "Save as", name: t.doc.path ?? name, filters: PDF })
    if (!path) return false
  }
  return !!(await attempt(async () => {
    const doc = await call<DocState>("doc.save", { doc: t.id, path: path ?? undefined })
    patchTab(t.id, { doc })
    toast.success(`Saved ${doc.name}`)
    await refreshRecent()
    return true
  }))
}

/** Goes in front of any other question, which comes back when the answer is to stay. */
const askUnsaved = (names: string[]) =>
  new Promise<"save" | "discard" | "cancel">((resolve) => {
    const waiting = get().ask
    set({ ask: { kind: "unsaved", names, resolve: (v) => (set({ ask: waiting }), resolve(v)) } })
  })

/** Closes tabs, offering to save changes. False when the user backs out. */
export async function closeTabs(ids: number[]): Promise<boolean> {
  // Already being asked: the answer decides.
  if (get().ask?.kind === "unsaved") return false
  await settle(3000)
  const busy = new Set(running.values())
  const dirty = ids.map(tabById).filter((t) => t && (t.doc.dirty || busy.has(t.id)))
  if (dirty.length) {
    const answer = await askUnsaved(dirty.map((t) => t!.doc.name))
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
/** Runs a long command with a progress entry the user can cancel. */
export async function runJob<T>(label: string, command: string, args: Record<string, unknown>): Promise<T | undefined> {
  const id = `job-${++jobs}`
  set((s) => ({ jobs: [...s.jobs, { id, label, done: 0, total: 0 }] }))
  const out = await attempt(() => call<T>(command, { ...args, job: id }))
  set((s) => ({ jobs: s.jobs.filter((j) => j.id !== id) }))
  return out
}
export function watchJobs() {
  host.on("job", (p: { id: string; done: number; total: number }) =>
    set((s) => ({ jobs: s.jobs.map((j) => (j.id === p.id ? { ...j, ...p } : j)) })),
  )
}

/** Looks for a new version. Quiet unless the user asked. */
export async function checkForUpdate(manual: boolean) {
  try {
    const u = await host.checkUpdate()
    if (u) set({ dialog: { kind: "update", version: u.version, notes: u.notes, install: (cb) => u.install(cb) } })
    else if (manual) toast.success("You have the latest version.")
  } catch (e) {
    if (manual) toast.error(e instanceof CommandError ? e.message : "Could not check for updates. Check your connection and try again.")
  }
}
