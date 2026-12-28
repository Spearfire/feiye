import { createElement } from "react"
import { toast } from "sonner"
import { QuietUpdates } from "@/components/quiet-updates"
import { attempt, closeTabs, openFiles } from "./docs"
import { call, CommandError, host, type Update } from "./host"
import { get, set } from "./store"

const DAY = 24 * 60 * 60 * 1000

interface Reopen {
  version: string
  paths: string[]
  active: string | null
}

export async function checkForUpdate(manual: boolean) {
  try {
    const update = await host.checkUpdate()
    if (!update) return void (manual && toast.success("You have the latest version."))
    const show = () => set({ dialog: { kind: "update", update } })
    if (manual) return show()
    await update.download(() => {})
    if (!get().prefs.update_check) return
    toast(`Version ${update.version} Is Ready`, {
      id: "update",
      duration: Infinity,
      description: createElement(QuietUpdates),
      action: { label: "Update", onClick: show },
      cancel: { label: "Later", onClick: () => {} },
    })
  } catch (e) {
    if (manual) toast.error(e instanceof CommandError ? e.message : "Could not check for updates. Check your connection and try again.")
  }
}
export function watchUpdates() {
  const look = () => void (get().prefs.update_check && !get().prefs.lockdown && checkForUpdate(false))
  setTimeout(look, 5000)
  setInterval(look, DAY)
}

export async function installUpdate(update: Update, onProgress: (fraction: number | null) => void): Promise<boolean> {
  await update.download(onProgress)
  const { tabs, active } = get()
  const path = (id: number | null) => tabs.find((t) => t.id === id)?.doc.path ?? null
  const reopen: Reopen = { version: update.version, paths: tabs.flatMap((t) => t.doc.path ?? []), active: path(active) }
  if (!(await closeTabs(tabs.map((t) => t.id)))) return false
  await call("settings.set", { reopen }).catch(() => {})
  try {
    await update.install()
  } catch (e) {
    await openAgain([])
    throw e
  }
  return true
}
export async function openAgain(asked: string[]) {
  const { reopen } = await call<{ reopen?: Reopen | null }>("settings.get").catch(() => ({ reopen: null }))
  if (!reopen) return void (asked.length && (await openFiles(asked)))
  await attempt(() => call("settings.set", { reopen: null }))
  const updated = reopen.version === (await host.version())
  await openFiles(updated ? reopen.paths : [...reopen.paths, ...asked])
  const front = get().tabs.find((t) => t.doc.path === reopen.active)
  if (front && (updated || !asked.length)) set({ active: front.id })
}
