import { Combine, FileImage, FilePlus2, FolderOpen, Pin, PinOff, X } from "lucide-react"
import { Mark } from "@/components/mark"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { runAction } from "@/lib/actions"
import { adopt, attempt, IMAGES, openFiles } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { set, useStore } from "@/lib/store"
import type { DocState, RecentFile } from "@/lib/types"

export function Welcome() {
  const recent = useStore((s) => s.recent)
  const update = (path: string, patch: object) => attempt(async () => set({ recent: await call<RecentFile[]>("recent.update", { path, ...patch }) }))
  const fromImages = async () => {
    const paths = await host.pickOpen({ title: "Choose images", multiple: true, filters: IMAGES })
    if (paths.length) await adopt(attempt(() => call<DocState>("create.from_images", { paths })))
  }
  return (
    <main className="bg-desk min-h-0 flex-1 overflow-y-auto">
      <div className="mx-auto flex min-h-full w-full max-w-2xl flex-col justify-center gap-8 px-6 py-12">
        <div className="flex flex-col items-center gap-4 text-center">
          <Mark className="size-14" />
          <h1 className="text-2xl font-semibold tracking-tight">Song PDF Viewer</h1>
        </div>
        <div className="grid grid-cols-4 gap-3">
          {([
            [FolderOpen, "Open", () => openFiles()],
            [Combine, "Combine", () => runAction("file.merge")],
            [FileImage, "From images", fromImages],
            [FilePlus2, "Blank page", () => runAction("file.new")],
          ] as const).map(([Icon, label, run], i) => (
            <Button key={label} variant={i ? "outline" : "default"} className="h-20 flex-col gap-2" onClick={() => void run()}>
              <Icon className="size-5" />
              {label}
            </Button>
          ))}
        </div>
        {recent.length > 0 && (
          <section className="bg-card rounded-xl border">
            <header className="flex h-11 items-center justify-between border-b pr-2 pl-4">
              <h2 className="text-[13px] font-semibold">Recent files</h2>
              <Button variant="ghost" size="sm" className="text-muted-foreground text-xs"
                onClick={() => void attempt(async () => (await call("recent.clear"), set({ recent: await call<RecentFile[]>("recent.list") })))}>
                Clear
              </Button>
            </header>
            <ul className="max-h-80 overflow-y-auto p-1.5">
              {recent.map((f) => (
                <li key={f.path} className="group hover:bg-accent relative flex h-12 items-center rounded-md pr-1.5">
                  <button className="grid min-w-0 flex-1 gap-0.5 px-2.5 text-left outline-none focus-visible:underline" onClick={() => void openFiles([f.path])}>
                    <span className="truncate text-[13px] font-medium">{f.name}</span>
                    <span className="text-muted-foreground truncate text-xs">{f.path}</span>
                  </button>
                  <div className="flex opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
                    <IconButton icon={f.pinned ? PinOff : Pin} label={f.pinned ? "Unpin" : "Pin"} onClick={() => void update(f.path, { pinned: !f.pinned })} />
                    <IconButton icon={X} label="Remove from list" onClick={() => void update(f.path, { remove: true })} />
                  </div>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
    </main>
  )
}
