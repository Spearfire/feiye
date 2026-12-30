import { useState } from "react"
import { toast } from "sonner"
import { Check, Choice, NumberInput, Row } from "@/components/parts"
import { FieldDescription } from "@/components/ui/field"
import { adopt, refresh, runJob } from "@/lib/docs"
import { useTab } from "@/lib/store"
import type { DocState } from "@/lib/types"
import { plural } from "@/lib/utils"
import { goTo } from "@/viewer/api"
import { useOcrLanguage } from "./document-dialogs"
import { close, Modal } from "./modal"

export function ScanDialog() {
  const tab = useTab()
  const [where, setWhere] = useState<"new" | "here">("new")
  const [after, setAfter] = useState((tab?.view.page ?? 0) + 1)
  const [straighten, setStraighten] = useState(true)
  const [read, setRead] = useState(true)
  const { language, none, ui } = useOcrLanguage(read)
  const go = async () => {
    close()
    const into = where === "here" ? tab : null
    const r = await runJob<{ pages: number; doc: DocState | null }>("Scanning", "scan.run", { doc: into?.id, at: after, straighten })
    if (!r?.pages) return
    if (r.doc) await adopt(Promise.resolve(r.doc))
    const id = r.doc?.id ?? into!.id
    if (into) {
      await refresh(id)
      goTo(after)
    }
    if (read && language) {
      const pages = Array.from({ length: r.pages }, (_, i) => i + (into ? after : 0))
      await runJob("Recognizing Text", "ocr.run", { doc: id, pages, language, skip_text_pages: false })
      await refresh(id)
    }
    toast.success(`${plural(r.pages, "page")} scanned`)
  }
  return (
    <Modal title="Scan to PDF" width={480} action="Scan" onAction={go}>
      {tab && <Row label="Put the Pages In"><Choice label="Put the Pages In" value={where} onChange={setWhere} options={[["new", "A New Document"], ["here", "This Document"]]} /></Row>}
      {tab && where === "here" && <Row label="After Page"><NumberInput label="After Page" min={0} max={tab.doc.page_count} value={after} onChange={(n) => setAfter(Math.round(n))} /></Row>}
      <Check label="Straighten Crooked Pages" checked={straighten} onChange={setStraighten} />
      <Check label="Recognize the Text, So It Can Be Searched" checked={read && !none} disabled={none} onChange={setRead} />
      {read && ui}
      <FieldDescription>Windows asks for the scanner, color and resolution next. Everything stays on this PC.</FieldDescription>
    </Modal>
  )
}
