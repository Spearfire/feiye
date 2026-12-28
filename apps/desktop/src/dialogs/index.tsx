import { memo, type ComponentType } from "react"
import { useStore, type AskState, type DialogState } from "@/lib/store"
import { AboutDialog, ConfirmDialog, GotoDialog, PaletteDialog, PasswordDialog, RecoverDialog, RedactionsDialog, ShortcutsDialog, UnsavedDialog, UpdateDialog } from "./app-dialogs"
import { AccessDialog } from "./access-dialog"
import { BatchDialog } from "./batch-dialog"
import { DecorDialog, LabelsDialog, LinkDialog } from "./content-dialogs"
import { ExportDialog, ExtractDialog, InsertDialog, MergeDialog, OcrDialog, OptimizeDialog, PropertiesDialog } from "./document-dialogs"
import { CalibrateDialog, CropDialog, ReplaceDialog, ResizeDialog, ZoomDialog } from "./page-dialogs"
import { FieldDialog } from "./field-dialog"
import { WithTab } from "./modal"
import { PrintDialog } from "./print-dialog"
import { SettingsDialog } from "./settings-dialog"
import { Shade } from "./shade"
import { ProtectDialog, SanitizeDialog, SignDialog, SignPadDialog, TimestampDialog } from "./security-dialogs"

type Kind = NonNullable<DialogState>["kind"]
/** Dialogs that act on the open document receive it as `tab`. */
const DOCUMENT: Partial<Record<Kind, ComponentType<any>>> = {
  print: PrintDialog, properties: PropertiesDialog, protect: ProtectDialog, sanitize: SanitizeDialog, timestamp: TimestampDialog, optimize: OptimizeDialog, ocr: OcrDialog, insert: InsertDialog,
  crop: CropDialog, resize: ResizeDialog, replace: ReplaceDialog, zoom: ZoomDialog, extract: ExtractDialog, labels: LabelsDialog, export: ExportDialog, decor: DecorDialog, sign: SignDialog, link: LinkDialog, calibrate: CalibrateDialog, access: AccessDialog, field: FieldDialog, goto: GotoDialog,
}
const APP: Partial<Record<Kind, ComponentType<any>>> = {
  settings: SettingsDialog, shortcuts: ShortcutsDialog, about: AboutDialog, palette: PaletteDialog, merge: MergeDialog, batch: BatchDialog, "sign-pad": SignPadDialog,
  update: UpdateDialog,
}
const ASK: Record<AskState["kind"], ComponentType<any>> = { password: PasswordDialog, unsaved: UnsavedDialog, confirm: ConfirmDialog, recover: RecoverDialog, redactions: RedactionsDialog }
export const Dialogs = memo(function Dialogs() {
  const ask = useStore((s) => s.ask)
  const Ask = ask && ASK[ask.kind]
  return <><Shade /><Current />{Ask && <Ask key={JSON.stringify(ask)} {...ask} />}</>
})
function Current() {
  const dialog = useStore((s) => s.dialog)
  if (!dialog) return null
  const Free = APP[dialog.kind]
  if (Free) return <Free {...dialog} />
  const Bound = DOCUMENT[dialog.kind]!
  return <WithTab>{(tab) => <Bound key={tab.id} tab={tab} {...dialog} />}</WithTab>
}
