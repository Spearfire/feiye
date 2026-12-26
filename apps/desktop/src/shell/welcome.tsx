import { Combine, FileImage, FilePlus2, FileText, FolderOpen, Pin, PinOff, X } from "lucide-react"
import { Wordmark } from "@/components/mark"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Card, CardAction, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Item, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from "@/components/ui/item"
import { ScrollArea } from "@/components/ui/scroll-area"
import { useMiddle } from "@/lib/pixels"
import { runAction } from "@/lib/actions"
import { adopt, attempt, IMAGES, openFiles } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { set, useStore } from "@/lib/store"
import type { DocState, RecentFile } from "@/lib/types"

export function Welcome() {
  const middle = useMiddle<HTMLDivElement>(48)
  const recent = useStore((s) => s.recent)
  const update = (path: string, patch: object) => attempt(async () => set({ recent: await call<RecentFile[]>("recent.update", { path, ...patch }) }))
  const fromImages = async () => {
    const paths = await host.pickOpen({ title: "Choose images", multiple: true, filters: IMAGES })
    if (paths.length) await adopt(attempt(() => call<DocState>("create.from_images", { paths })))
  }
  return (
    <main className="bg-background min-h-0 flex-1 overflow-y-auto" style={{ scrollbarGutter: "stable both-edges" }}>
      <div ref={middle} data-center className="flex w-[624px] flex-col gap-10">
        <div className="flex flex-col items-center gap-4 text-center">
          <h1><Wordmark className="h-10 w-40" /></h1>
        </div>
        <div className="grid grid-cols-4 gap-4">
          {([
            [FolderOpen, "Open", () => openFiles()],
            [Combine, "Combine", () => runAction("file.merge")],
            [FileImage, "From images", fromImages],
            [FilePlus2, "Blank page", () => runAction("file.new")],
          ] as const).map(([Icon, label, run]) => (
            <Button key={label} variant="outline" className="h-16 flex-col gap-2" onClick={() => void run()}>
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
                <Button variant="ghost" size="sm" className="w-words" onClick={() => void attempt(async () => (await call("recent.clear"), set({ recent: await call<RecentFile[]>("recent.list") })))}>Clear</Button>
              </CardAction>
            </CardHeader>
            <CardContent>
              <ScrollArea className="-mx-2 max-h-80"><ItemGroup className="gap-0!">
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
              </ItemGroup></ScrollArea>
            </CardContent>
          </Card>
        )}
      </div>
    </main>
  )
}
