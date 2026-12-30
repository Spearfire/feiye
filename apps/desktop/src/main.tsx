import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import { App } from "./app"
import "./index.css"
import { openDialog } from "./lib/actions"
import { installShortcuts } from "./lib/shortcuts"
import { closeTabs, loadPrefs, offerDefault, openFiles, refresh, watchJobs } from "./lib/docs"
import { call, host, initHost } from "./lib/host"
import { keepCopies, offerRecovery } from "./lib/recovery"
import { get, patchView, set, useStore } from "./lib/store"
import { watchPixels } from "./lib/pixels"
import { isDark } from "./lib/theme"
import { checkForUpdate, openAgain, watchUpdates } from "./lib/updates"

async function start() {
  watchPixels()
  await initHost()
  useStore.subscribe(({ prefs }, was) => prefs.hide_screen !== was.prefs.hide_screen && host.hideFromScreen(prefs.hide_screen))
  await loadPrefs().catch(() => {})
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
    await openAgain(await invoke<string[]>("ready"))
    watchUpdates()
  }
  if (host.kind === "browser") Object.assign(window, { app: { open: (p: string) => openFiles([p]), call, get, refresh, dialog: openDialog, set, view: patchView, host, checkForUpdate, offerDefault, openAgain } })
  keepCopies()
  await offerRecovery()
  if (host.kind === "app") await offerDefault()
}
void start()
