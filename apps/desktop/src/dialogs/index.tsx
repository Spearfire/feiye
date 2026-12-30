import { memo, type ComponentType } from "react"
import { useStore, type AskState, type DialogState } from "@/lib/store"
import { AboutDialog, ConfirmDialog, GotoDialog, PaletteDialog, PasswordDialog, RecoverDialog, RedactionsDialog, UnsavedDialog, UpdateDialog } from "./app-dialogs"
import { ShortcutsDialog } from "./shortcuts-dialog"
import { AccessDialog } from "./access-dialog"
import { BatchDialog } from "./batch-dialog"
import { CollectDialog } from "./collect-dialog"
import { ContentsDialog, DecorDialog, LabelsDialog, LinkDialog } from "./content-dialogs"
import { DetailsDialog } from "./details-dialog"
import { ExportDialog, ExtractDialog, InsertDialog, MergeDialog, OcrDialog, OptimizeDialog, PropertiesDialog } from "./document-dialogs"
import { CalibrateDialog, CropDialog, ReplaceDialog, ResizeDialog, ZoomDialog } from "./page-dialogs"
import { FieldDialog } from "./field-dialog"
import { FolderDialog } from "./folder-dialog"
import { InkDialog } from "./ink-dialog"
import { LockDialog, ShareDialog } from "./lock-dialog"
import { WithTab } from "./modal"
import { PrintDialog } from "./print-dialog"
import { ScanDialog } from "./scan-dialog"
import { SettingsDialog } from "./settings-dialog"
import { Shade } from "./shade"
import { ProtectDialog, SanitizeDialog, SignDialog, SignPadDialog, TimestampDialog, PreserveDialog } from "./security-dialogs"

type Kind = NonNullable<DialogState>["kind"]
const DOCUMENT: Partial<Record<Kind, ComponentType<any>>> = {
  print: PrintDialog, properties: PropertiesDialog, protect: ProtectDialog, lock: LockDialog, sanitize: SanitizeDialog, timestamp: TimestampDialog, preserve: PreserveDialog, optimize: OptimizeDialog, inks: InkDialog, ocr: OcrDialog, insert: InsertDialog,
  crop: CropDialog, resize: ResizeDialog, replace: ReplaceDialog, zoom: ZoomDialog, extract: ExtractDialog, labels: LabelsDialog, contents: ContentsDialog, export: ExportDialog, decor: DecorDialog, sign: SignDialog, link: LinkDialog, calibrate: CalibrateDialog, access: AccessDialog, field: FieldDialog, goto: GotoDialog,
}
const APP: Partial<Record<Kind, ComponentType<any>>> = {
  settings: SettingsDialog, shortcuts: ShortcutsDialog, about: AboutDialog, palette: PaletteDialog, merge: MergeDialog, batch: BatchDialog, folder: FolderDialog, collect: CollectDialog, details: DetailsDialog, scan: ScanDialog, share: ShareDialog, "sign-pad": SignPadDialog,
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
