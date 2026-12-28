/** Right-click menu of the page area. What it offers depends on what is under the pointer. */
import { useState } from "react"
import { toast } from "sonner"
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuShortcut, ContextMenuTrigger } from "@/components/ui/context-menu"
import { byId, deleteSelected, findSelected, isEnabled, openDialog, runAction } from "@/lib/actions"
import { copyItems, duplicateItems, pasteItems } from "@/lib/clipboard"
import { addAnnots, change, IMAGES, setPrefs } from "@/lib/docs"
import { boundsOf, normRect } from "@/lib/geometry"
import { host } from "@/lib/host"
import { addBookmark, deletePages, duplicatePages, rotatePages } from "@/lib/pages"
import { patchTab, set, styleFor, useStore, get, type Tab } from "@/lib/store"
import type { ContentObject, Link, Point } from "@/lib/types"
import { goTo, markSelection, selectedRanges, viewer } from "./api"
import { describeTarget, followTarget } from "./link-layer"
import { loadText, rangeRects } from "./text"

type Under =
  | { kind: "page"; page: number; at: Point }
  | { kind: "text" }
  | { kind: "annot"; id: string }
  | { kind: "field"; id: string }
  | { kind: "content"; page: number; object: ContentObject }
  | { kind: "link"; page: number; link: Link }
  | null

let chosen: (() => unknown) | null = null
/** A menu whose commands run once it has given the focus back, so whatever they focus keeps it. */
export function Menu({ children }: { children: React.ReactNode }) {
  return (
    <ContextMenuContent className="min-w-52" onCloseAutoFocus={() => {
      const run = chosen
      chosen = null
      if (run) setTimeout(() => void run())
    }}>{children}</ContextMenuContent>
  )
}
export function Item({ children, run, keys, disabled, danger }: { children: React.ReactNode; run: () => unknown; keys?: string; disabled?: boolean; danger?: boolean }) {
  return (
    <ContextMenuItem disabled={disabled} variant={danger ? "destructive" : "default"} onSelect={() => (chosen = run)}>
      {children}
      {keys && <ContextMenuShortcut className="tracking-normal">{keys}</ContextMenuShortcut>}
    </ContextMenuItem>
  )
}
const ActionItem = ({ id }: { id: string }) => (
  <Item run={() => runAction(id)} keys={byId[id].keys?.[0]} disabled={!isEnabled(byId[id])}>{byId[id].label}</Item>
)
/** The same page commands on the page itself and on its thumbnail. */
export function PageItems({ page, count }: { page: number; count: number }) {
  return (
    <>
      <Item run={() => rotatePages(90, [page])}>Rotate Page Right</Item>
      <Item run={() => rotatePages(-90, [page])}>Rotate Page Left</Item>
      <Item run={() => (goTo(page), openDialog({ kind: "insert" }))}>Insert Pages…</Item>
      <Item run={() => duplicatePages([page])}>Duplicate Page</Item>
      <Item run={() => (goTo(page), openDialog({ kind: "extract" }))}>Extract Pages…</Item>
      <Item run={() => (goTo(page), openDialog({ kind: "crop" }))}>Crop Pages…</Item>
      <Item run={() => addBookmark(page)}>Add a Bookmark</Item>
      <ContextMenuSeparator />
      <Item danger disabled={count < 2} run={() => deletePages([page])}>Delete Page</Item>
    </>
  )
}

export function PageMenu({ tab, children }: { tab: Tab; children: React.ReactNode }) {
  const [under, setUnder] = useState<Under>(null)
  const clip = useStore((s) => s.clip)

  const look = (e: React.MouseEvent) => {
    const el = e.target as Element
    const find = (attr: string) => el.closest<HTMLElement>(`[${attr}]`)?.getAttribute(attr)
    const spot = viewer()?.locate(e.clientX, e.clientY)
    const page = spot?.page ?? tab.view.page
    const select = (id: string) => !tab.selected.includes(id) && patchTab(tab.id, { selected: [id] })
    const annot = find("data-annot") ?? find("data-handles-of")
    const field = get().prefs.right === "form" && tab.fields?.find((f) => f.id === find("data-field-id"))
    const content = find("data-content-item")
    const link = find("data-link")
    if (annot) return select(annot), setUnder({ kind: "annot", id: annot })
    if (field) return select(`field:${field.id}`), setUnder({ kind: "field", id: field.id })
    if (content) {
      const object = JSON.parse(content) as ContentObject
      return select(`content:${page}:${object.id}`), setUnder({ kind: "content", page, object })
    }
    if (link) return setUnder({ kind: "link", page, link: JSON.parse(link) })
    if (tab.selection) return setUnder({ kind: "text" })
    setUnder(spot ? { kind: "page", ...spot } : null)
  }

  const items = () => {
    if (!under) return <ViewItems />
    if (under.kind === "text")
      return (
        <>
          <ActionItem id="edit.copy" />
          <Item run={findSelected}>Find in Document</Item>
          <ContextMenuSeparator />
          <Item run={() => markSelection("highlight")}>Highlight</Item>
          <Item run={() => markSelection("underline")}>Underline</Item>
          <Item run={() => markSelection("strikeout")}>Strike Through</Item>
          <Item run={() => markSelection("replace")}>Suggest Other Words</Item>
          <Item run={linkSelection}>Add a Link…</Item>
          <Item run={() => addBookmark()}>Add a Bookmark</Item>
          <ContextMenuSeparator />
          <Item run={() => markSelection("redact")}>Mark for Redaction</Item>
        </>
      )
    if (under.kind === "annot") {
      const a = tab.annots?.find((a) => a.id === under.id)
      const locked = !!a?.locked || !a?.editable
      return (
        <>
          {a && ["textbox", "typewriter", "callout"].includes(a.kind) && <Item disabled={locked} run={() => set({ editing: { page: a.page, annot: a.id } })}>Edit Text</Item>}
          <Item run={() => setPrefs({ left: "comments" })}>Show in Comments</Item>
          <ContextMenuSeparator />
          <Item keys="Ctrl+C" run={copyItems}>Copy</Item>
          <Item run={duplicateItems}>Duplicate</Item>
          <Item run={() => change("annot.update", { id: under.id, patch: { locked: !a?.locked } })}>{a?.locked ? "Unlock" : "Lock"}</Item>
          <ContextMenuSeparator />
          <Item danger keys="Delete" disabled={locked} run={deleteSelected}>Delete</Item>
        </>
      )
    }
    if (under.kind === "field")
      return (
        <>
          <Item run={() => openDialog({ kind: "field", id: under.id })}>Field Properties…</Item>
          <ContextMenuSeparator />
          <Item danger keys="Delete" run={deleteSelected}>Delete</Item>
        </>
      )
    if (under.kind === "content") {
      const { object: o, page } = under
      return (
        <>
          {o.kind === "text" && <Item disabled={!o.editable} run={() => set({ editing: { page, content: JSON.stringify(o) } })}>Edit Text</Item>}
          {o.kind === "image" && <Item disabled={!o.editable} run={() => replacePicture(page, o.id)}>Replace Picture…</Item>}
          <ContextMenuSeparator />
          <Item danger keys="Delete" disabled={!o.editable} run={deleteSelected}>Delete</Item>
        </>
      )
    }
    if (under.kind === "link") {
      const { link, page } = under
      const found = link.id.startsWith("web-")
      return (
        <>
          <Item run={() => followTarget(link.target)}>Open Link</Item>
          {"url" in link.target && <Item run={() => navigator.clipboard.writeText(describeTarget(link.target)).then(() => void toast.success("Link copied"))}>Copy Link</Item>}
          {!found && (
            <>
              <ContextMenuSeparator />
              <Item run={() => openDialog({ kind: "link", page, rect: link.rect, id: link.id })}>Edit Link…</Item>
              <Item danger run={() => change("link.delete", { ids: [link.id] })}>Remove Link</Item>
            </>
          )}
        </>
      )
    }
    const { page, at } = under
    return (
      <>
        <Item keys="Ctrl+V" disabled={clip?.doc !== tab.id} run={() => pasteItems({ page, at })}>Paste</Item>
        <Item run={() => addAnnots([{ page, kind: "note", rect: normRect(at, [at[0] + 20, at[1] - 20]), color: styleFor(get().prefs, "note").color, icon: "Comment", contents: "" }], true).then(() => setPrefs({ left: "comments" }))}>Add a Note Here</Item>
        <Item run={() => set({ tool: "typewriter", editing: { page, at } })}>Type Here</Item>
        <ContextMenuSeparator />
        <ViewItems />
        <ContextMenuSeparator />
        <PageItems page={page} count={tab.doc.page_count} />
      </>
    )
  }
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild onContextMenu={look}>{children}</ContextMenuTrigger>
      <Menu>{items()}</Menu>
    </ContextMenu>
  )
}
const ViewItems = () => ["view.zoom_in", "view.zoom_out", "view.fit_page", "view.fit_width"].map((id) => <ActionItem key={id} id={id} />)

export async function replacePicture(page: number, id: string) {
  const [path] = await host.pickOpen({ title: "Choose a Picture", filters: IMAGES })
  if (path) await change("content.replace_image", { page, id, path })
}
async function linkSelection() {
  const t = get().tabs.find((t) => t.id === get().active)
  const [first] = t ? await selectedRanges(t) : []
  if (!t || !first) return
  const [page, from, to] = first
  const rects = rangeRects(await loadText(t.id, t.doc.revision, page), from, to)
  openDialog({ kind: "link", page, rect: boundsOf(rects.flatMap((r) => [[r[0], r[1]], [r[2], r[3]]] as Point[])) })
}
