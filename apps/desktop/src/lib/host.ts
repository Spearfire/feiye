/**
 * Everything the interface needs from its surroundings. Two adapters: Tauri (the app) and
 * plain HTTP (a browser tab talking to feiye-devserver). Only the start in main.tsx knows Tauri too.
 */
interface FileFilter {
  name: string
  extensions: string[]
}
export interface Update {
  version: string
  notes: string
  /** Fetches it once, however often it is asked for. */
  download(onProgress: (fraction: number | null) => void): Promise<void>
  /** Closes the app, which comes back as the new version. */
  install(): Promise<void>
}
interface Host {
  kind: "app" | "browser"
  call<T>(command: string, args: unknown): Promise<T>
  bytes(command: string, args: unknown): Promise<ArrayBuffer>
  on(event: string, cb: (payload: any) => void): void
  pickOpen(o: { title: string; filters?: FileFilter[]; multiple?: boolean }): Promise<string[]>
  pickSave(o: { title: string; name?: string; filters?: FileFilter[] }): Promise<string | null>
  pickFolder(title: string): Promise<string | null>
  setTitle(t: string): void
  setFullscreen(on: boolean): Promise<void>
  window: {
    minimize(): void
    toggleMaximize(): void
    /** Asks like the system's own close button would. */
    close(): void
    onMaximized(cb: (on: boolean) => void): () => void
  }
  /** Return true to allow the window to close. */
  onClose(cb: () => Promise<boolean>): void
  onDropFiles(cb: (paths: string[]) => void): void
  checkUpdate(): Promise<Update | null>
  version(): Promise<string>
}

export class CommandError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message)
  }
}
const asError = (e: any) => (e?.message ? new CommandError(e.code ?? "error", e.message) : new CommandError("error", String(e)))

async function tauriHost(): Promise<Host> {
  const [{ invoke }, { listen }, { getCurrentWindow }, dialog, app] = await Promise.all([
    import("@tauri-apps/api/core"),
    import("@tauri-apps/api/event"),
    import("@tauri-apps/api/window"),
    import("@tauri-apps/plugin-dialog"),
    import("@tauri-apps/api/app"),
  ])
  const win = getCurrentWindow()
  let found: Update | null = null
  return {
    kind: "app",
    call: (command, args) => invoke<any>("dispatch", { command, args: args ?? {} }).catch((e) => Promise.reject(asError(e))),
    bytes: (command, args) =>
      invoke<ArrayBuffer>("dispatch_bytes", { command, args: args ?? {} }).catch((e) => Promise.reject(asError(e))),
    on: (event, cb) => void listen(event, (e) => cb(e.payload)),
    async pickOpen(o) {
      const r = await dialog.open({ title: o.title, filters: o.filters, multiple: o.multiple ?? false })
      return r == null ? [] : Array.isArray(r) ? r : [r]
    },
    pickSave: (o) => dialog.save({ title: o.title, defaultPath: o.name, filters: o.filters }),
    pickFolder: (title) => dialog.open({ title, directory: true }) as Promise<string | null>,
    setTitle: (t) => void win.setTitle(t),
    setFullscreen: (on) => win.setFullscreen(on),
    window: {
      minimize: () => void win.minimize(),
      toggleMaximize: () => void win.toggleMaximize(),
      close: () => void win.close(),
      onMaximized(cb) {
        const update = () => void win.isMaximized().then(cb)
        update()
        const stop = win.onResized(update)
        return () => void stop.then((f) => f())
      },
    },
    onClose(cb) {
      void win.onCloseRequested(async (e) => {
        // Tells the window that somebody is dealing with it.
        void invoke("closing").catch(() => {})
        // A failure on the way must not leave a window that cannot be closed.
        if (!(await cb().catch(() => true))) e.preventDefault()
      })
    },
    onDropFiles(cb) {
      void import("@tauri-apps/api/webview").then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((e) => {
          if (e.payload.type === "drop") cb(e.payload.paths)
        }),
      )
    },
    async checkUpdate() {
      if (!(await invoke<boolean>("updates_configured"))) throw new CommandError("no_channel", "This build has no update channel.")
      const [{ check }, { relaunch }] = await Promise.all([
        import("@tauri-apps/plugin-updater"),
        import("@tauri-apps/plugin-process"),
      ])
      const u = await check()
      if (!u) return null
      if (found?.version === u.version) {
        void u.close()
        return found
      }
      let fetched: Promise<void> | undefined
      let report: (fraction: number | null) => void
      const fetchIt = () => {
        let total = 0
        let done = 0
        return u.download((e) => {
          if (e.event === "Started") total = e.data.contentLength ?? 0
          if (e.event === "Progress") {
            done += e.data.chunkLength
            report(total ? done / total : null)
          }
        })
      }
      found = {
        version: u.version,
        notes: u.body ?? "",
        download(onProgress) {
          report = onProgress
          return (fetched ??= fetchIt().catch((e) => {
            fetched = undefined
            throw e
          }))
        },
        async install() {
          await u.install()
          // On Windows the installer has closed the app by now and starts it again.
          await relaunch()
        },
      }
      return found
    },
    version: () => app.getVersion(),
  }
}

function browserHost(): Host {
  const listeners = new Map<string, ((p: any) => void)[]>()
  const post = async (command: string, args: unknown) => {
    const r = await fetch(`/cmd/${command}`, { method: "POST", body: JSON.stringify(args ?? {}) })
    if (!r.ok) throw asError(await r.json().catch(() => r.statusText))
    return r
  }
  setInterval(async () => {
    if (!listeners.size) return
    const list = await fetch("/events").then((r) => r.json()).catch(() => [])
    for (const e of list) listeners.get(e.event)?.forEach((cb) => cb(e.payload))
  }, 500)
  const ask = async (title: string, initial = "") => window.prompt(title, initial) || null
  return {
    kind: "browser",
    call: async (c, a) => (await post(c, a)).json(),
    bytes: async (c, a) => (await post(c, a)).arrayBuffer(),
    on: (event, cb) => void listeners.set(event, [...(listeners.get(event) ?? []), cb]),
    pickOpen: async (o) => (await ask(o.title))?.split("|") ?? [],
    pickSave: (o) => ask(o.title, o.name),
    pickFolder: (title) => ask(title),
    setTitle: (t) => void (document.title = t),
    setFullscreen: async (on) => {
      await (on ? document.documentElement.requestFullscreen() : document.fullscreenElement && document.exitFullscreen())
    },
    window: { minimize() {}, toggleMaximize() {}, close() {}, onMaximized: () => () => {} },
    onClose: () => {},
    onDropFiles: () => {},
    checkUpdate: async () => null,
    version: async () => "dev",
  }
}

export let host: Host
export async function initHost() {
  host = "__TAURI_INTERNALS__" in window ? await tauriHost() : browserHost()
}
/** Shorthand for JSON commands. */
export const call = <T = void>(command: string, args: unknown = {}) => host.call<T>(command, args)
