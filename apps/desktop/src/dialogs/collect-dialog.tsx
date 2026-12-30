import { TriangleAlert } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { Choice, Row } from "@/components/parts"
import { FieldDescription } from "@/components/ui/field"
import { Item, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from "@/components/ui/item"
import { runJob } from "@/lib/docs"
import { host } from "@/lib/host"
import { plural } from "@/lib/utils"
import { openAction } from "./document-dialogs"
import { useFiles } from "./file-list"
import { close, Modal } from "./modal"

interface Collected { forms: number; fields: number; left: { name: string; reason: string }[] }

export function CollectDialog() {
  const files = useFiles()
  const [format, setFormat] = useState<"xlsx" | "csv">("xlsx")
  const [left, setLeft] = useState<Collected["left"]>([])
  const run = async () => {
    const path = await host.pickSave({ title: "Save the Answers", name: `Form Answers.${format}`, filters: [{ name: format === "xlsx" ? "Excel Workbook" : "Comma-Separated Values", extensions: [format] }] })
    const r = path && (await runJob<Collected>("Reading Forms", "form.collect", { files: files.args, path, format }))
    if (!r) return
    toast.success(`Answers from ${plural(r.forms, "form")} saved`, openAction(path))
    if (r.left.length) setLeft(r.left)
    else close()
  }
  if (left.length) return (
    <Modal title={`${plural(left.length, "file")} left out`} width={560}>
      <ItemGroup className="gap-2">
        {left.map((l, i) => (
          <Item key={i} variant="outline" size="xs" role="listitem">
            <ItemMedia variant="icon"><TriangleAlert /></ItemMedia>
            <ItemContent className="min-w-0"><ItemTitle className="block w-full truncate">{l.name}</ItemTitle><ItemDescription className="line-clamp-none">{l.reason}</ItemDescription></ItemContent>
          </Item>
        ))}
      </ItemGroup>
    </Modal>
  )
  return (
    <Modal title="Form Answers to a Spreadsheet" width={560} action="Save" disabled={!files.count} onAction={run}>
      <FieldDescription>Every form becomes one row, every field one column. The forms stay as they are.</FieldDescription>
      {files.ui}
      <Row label="Save As"><Choice label="Save As" value={format} onChange={setFormat} options={[["xlsx", "Excel Workbook"], ["csv", "CSV"]]} /></Row>
    </Modal>
  )
}
