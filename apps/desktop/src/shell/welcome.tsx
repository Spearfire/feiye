import { Combine, FileImage, FilePlus2, FileText, FolderOpen, Pin, PinOff, X } from "lucide-react"
import { Mark } from "@/components/mark"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Card, CardAction, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Item, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from "@/components/ui/item"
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
    <main className="bg-background min-h-0 flex-1 overflow-y-auto">
      <div className="mx-auto flex min-h-full w-full max-w-2xl flex-col justify-center gap-8 px-6 py-12">
        <div className="flex flex-col items-center gap-4 text-center">
          <Mark className="size-14" />
          <h1 className="text-xl font-medium tracking-tight">Feiye</h1>
        </div>
        <div className="grid grid-cols-4 gap-3">
          {([
            [FolderOpen, "Open", () => openFiles()],
            [Combine, "Combine", () => runAction("file.merge")],
            [FileImage, "From images", fromImages],
            [FilePlus2, "Blank page", () => runAction("file.new")],
          ] as const).map(([Icon, label, run], i) => (
            <Button key={label} variant={i ? "outline" : "default"} className="h-16 flex-col gap-2" onClick={() => void run()}>
              <Icon className="size-4!" />
              {label}
            </Button>
          ))}
        </div>
        {recent.length > 0 && (
          <Card>
            <CardHeader>
              <CardTitle>Recent files</CardTitle>
              <CardAction>
                <Button variant="ghost" size="sm" onClick={() => void attempt(async () => (await call("recent.clear"), set({ recent: await call<RecentFile[]>("recent.list") })))}>Clear</Button>
              </CardAction>
            </CardHeader>
            <CardContent>
              <ItemGroup className="-mx-2 max-h-80 w-auto gap-0! overflow-y-auto">
                {recent.map((f) => (
                  <div key={f.path} className="group relative">
                    <Item asChild size="xs" className="flex-nowrap pr-20">
                      <a href="#" onClick={(e) => (e.preventDefault(), void openFiles([f.path]))}>
                        <ItemMedia variant="icon"><FileText /></ItemMedia>
                        <ItemContent className="min-w-0">
                          <ItemTitle className="block max-w-full truncate">{f.name}</ItemTitle>
                          <ItemDescription className="line-clamp-1 break-all">{f.path}</ItemDescription>
                        </ItemContent>
                      </a>
                    </Item>
                    <div className="absolute inset-y-0 right-2 flex items-center opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
                      <IconButton icon={f.pinned ? PinOff : Pin} label={f.pinned ? "Unpin" : "Pin"} onClick={() => void update(f.path, { pinned: !f.pinned })} />
                      <IconButton icon={X} label="Remove from list" onClick={() => void update(f.path, { remove: true })} />
                    </div>
                  </div>
                ))}
              </ItemGroup>
            </CardContent>
          </Card>
        )}
      </div>
    </main>
  )
}
