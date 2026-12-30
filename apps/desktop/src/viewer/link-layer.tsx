import { memo, useEffect, useRef, useState } from "react"
import { toast } from "sonner"
import { openDialog } from "@/lib/actions"
import { copyText } from "@/lib/clipboard"
import { attempt, confirm } from "@/lib/docs"
import type { PageTransform } from "@/lib/geometry"
import { call } from "@/lib/host"
import { get, type Tab } from "@/lib/store"
import type { Link, LinkTarget, Rect } from "@/lib/types"
import { cn } from "@/lib/utils"
import { goTo, turnPage } from "./api"

const cache = new Map<string, Promise<Link[]>>()
function loadLinks(doc: number, revision: number, page: number) {
  const key = `${doc}:${revision}:${page}`
  let p = cache.get(key)
  if (!p) {
    p = Promise.all([
      call<Link[]>("link.list", { doc, page }).catch(() => []),
      call<{ url: string; rects: Rect[] }[]>("page.web_links", { doc, page }).catch(() => []),
    ]).then(([links, web]) => {
      const covered = (r: Rect) => links.some((l) => l.rect[0] <= r[2] && l.rect[2] >= r[0] && l.rect[1] <= r[3] && l.rect[3] >= r[1])
      const plain = web.flatMap((w, i) =>
        w.rects.filter((r) => !covered(r)).map((rect, k) => ({ id: `web-${i}-${k}`, rect, target: { url: w.url } })),
      )
      return [...links, ...plain]
    })
    cache.set(key, p)
    if (cache.size > 80) cache.delete(cache.keys().next().value!)
  }
  return p
}

export function describeTarget(t: LinkTarget) {
  if ("page" in t) return `Go to Page ${t.page + 1}`
  if ("url" in t) return t.url
  if ("file" in t) return `Opens another file: ${t.file}`
  if ("action" in t) return t.action
  return `Blocked: ${t.blocked}`
}
export async function followLink({ rect, target }: Link, doc: number, page: number) {
  if (!("url" in target) || get().prefs.lockdown) return followTarget(target)
  const trick = await call<string | null>("link.check", { doc, page, rect, url: target.url }).catch(() => null)
  return followTarget(target, trick)
}
export async function followTarget(t: LinkTarget, trick: string | null = null) {
  if ("page" in t) return goTo(t.page, t.y)
  if ("url" in t && get().prefs.lockdown) {
    const copy = () => void attempt(() => copyText(t.url))
    return void toast.warning("Lockdown is on, so links are not opened.", { description: t.url, action: { label: "Copy", onClick: copy } })
  }
  if ("url" in t) {
    const sure = trick ? confirm("This Link May Be a Trick", `${trick} The full address is ${t.url}`, "Open Anyway", true) : confirm("Open This Link?", t.url, "Open in Browser")
    if (await sure) await attempt(() => call("platform.open_url", { url: t.url }))
    return
  }
  if ("action" in t) {
    if (t.action === "NextPage") return turnPage(1)
    if (t.action === "PrevPage") return turnPage(-1)
    if (t.action === "FirstPage") return goTo(0)
    if (t.action === "LastPage") return goTo(Infinity)
  }
  toast.warning("file" in t ? "Links to other files are not opened automatically." : "This action is blocked for your safety.", {
    description: describeTarget(t),
  })
}

export const LinkLayer = memo(function LinkLayer({ tab, page, t, active, editing }: { tab: Tab; page: number; t: PageTransform; active: boolean; editing: boolean }) {
  const [links, setLinks] = useState<Link[]>([])
  const pressed = useRef([0, 0])
  useEffect(() => {
    if (!active) return
    let live = true
    void loadLinks(tab.id, tab.doc.revision, page).then((l) => live && setLinks(l))
    return () => {
      live = false
    }
  }, [tab.id, tab.doc.revision, page, active])
  return links.map((l) => (
    <button
      key={l.id}
      data-interactive
      data-testid="link"
      data-link={JSON.stringify(l)}
      title={describeTarget(l.target)}
      aria-label={describeTarget(l.target)}
      tabIndex={-1}
      className={cn("hover:bg-marker/10 absolute cursor-pointer rounded-[2px]", editing && !l.id.startsWith("web-") && "border-marker/60 border border-dashed")}
      style={{ ...t.box(l.rect), cursor: "pointer" }}
      onPointerDown={(e) => (pressed.current = [e.clientX, e.clientY])}
      onClick={(e) => {
        if (e.detail && Math.hypot(e.clientX - pressed.current[0], e.clientY - pressed.current[1]) > 5) return
        if (editing && !l.id.startsWith("web-")) void openDialog({ kind: "link", page, rect: l.rect, id: l.id })
        else void followLink(l, tab.id, page)
      }}
    />
  ))
})
