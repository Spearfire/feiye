import { FileText, Plus, X } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Item, ItemActions, ItemContent, ItemGroup, ItemMedia, ItemTitle } from "@/components/ui/item"
import { attempt, PDF, probe } from "@/lib/docs"
import { call, host } from "@/lib/host"
import { get, type Tab } from "@/lib/store"
import { cn, fileName, plural } from "@/lib/utils"

interface Input { doc?: number; path?: string; password?: string; name: string; count: number }
const fromTab = (t: Tab): Input => ({ doc: t.id, name: t.doc.name, count: t.doc.page_count })

/** The PDFs that something is done to: chosen one by one, by folder, or because they are open. */
export function useFiles() {
  const { tabs, active } = get()
  const [files, setFiles] = useState<Input[]>(tabs.filter((t) => t.id === active).map(fromTab))
  const others = tabs.filter((t) => !files.some((f) => f.doc === t.id || (f.path && f.path === t.doc.path)))
  const add = async (more: string[]) => {
    for (const path of more) {
      const found = await probe(path)
      if (found) setFiles((l) => (l.some((f) => f.path === path) ? l : [...l, { path, password: found.password, name: fileName(path), count: found.page_count }]))
    }
  }
  const addFiles = async () => add(await host.pickOpen({ title: "Add Files", multiple: true, filters: PDF }))
  const addFolder = async () => {
    const dir = await host.pickFolder("Add Every PDF in a Folder")
    const inside = dir && (await attempt(() => call<string[]>("folder.list", { dir })))
    if (!inside) return
    if (inside.length) await add(inside)
    else toast.info("There are no PDFs in this folder.")
  }
  const ui = (
    <>
      {files.length > 0 && (
        <ItemGroup className="gap-2">
          {files.map((f, i) => (
            <Item key={f.doc ?? f.path} variant="outline" size="xs" role="listitem">
              <ItemMedia variant="icon"><FileText /></ItemMedia>
              <ItemContent className="min-w-0"><ItemTitle className="block w-full truncate" title={f.path ?? f.name}>{f.name}</ItemTitle></ItemContent>
              <ItemActions className="gap-1">
                <span className="text-muted-foreground text-xs tabular-nums">{plural(f.count, "page")}</span>
                <IconButton type="button" icon={X} label="Leave Out" onClick={() => setFiles(files.filter((_, k) => k !== i))} />
              </ItemActions>
            </Item>
          ))}
        </ItemGroup>
      )}
      <div className={cn("grid gap-2", others.length ? "grid-cols-[round(calc((100%-16px)/3),var(--dot))_minmax(0,1fr)_round(calc((100%-16px)/3),var(--dot))]" : "w-[round(down,100%,calc(2*var(--dot)))] grid-cols-2")}>
        <Button type="button" variant="outline" onClick={() => void addFiles()}><Plus />Add Files</Button>
        <Button type="button" variant="outline" onClick={() => void addFolder()}><Plus />Add Folder</Button>
        {others.length > 0 && <Button type="button" variant="outline" onClick={() => setFiles([...files, ...others.map(fromTab)])}><Plus />Add Open Files</Button>}
      </div>
    </>
  )
  return { count: files.length, args: files.map(({ doc, path, password }) => ({ doc, path, password })), ui }
}
