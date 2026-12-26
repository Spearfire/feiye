import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import { App } from "./app"
import "./index.css"
import { installShortcuts, openDialog } from "./lib/actions"
import { checkForUpdate, closeTabs, loadPrefs, openFiles, refresh, watchJobs } from "./lib/docs"
import { call, host, initHost } from "./lib/host"
import { keepCopies, offerRecovery } from "./lib/recovery"
import { get, patchView, set } from "./lib/store"
import { watchPixels } from "./lib/pixels"
import { isDark } from "./lib/theme"

async function start() {
  watchPixels()
  await initHost()
  await loadPrefs().catch(() => {})
  // Before the first paint, so a dark window never starts white.
  document.documentElement.classList.toggle("dark", isDark(get().prefs.theme))
  watchJobs()
  installShortcuts()
  host.onDropFiles((paths) => void openFiles(paths))
  host.onClose(() => closeTabs(get().tabs.map((t) => t.id)))
  host.on("open-files", (paths: string[]) => void openFiles(paths))
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  )
  if (host.kind === "app") {
    const { invoke } = await import("@tauri-apps/api/core")
    const paths = await invoke<string[]>("ready")
    if (paths.length) await openFiles(paths)
    if (get().prefs.update_check) setTimeout(() => void checkForUpdate(false), 5000)
  }
  if (host.kind === "browser") Object.assign(window, { feiye: { open: (p: string) => openFiles([p]), call, get, refresh, dialog: openDialog, set, view: patchView } })
  keepCopies()
  await offerRecovery()
}
void start()
