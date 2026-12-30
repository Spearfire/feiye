import { useState } from "react"
import { TextInput } from "@/components/parts"
import { FieldDescription } from "@/components/ui/field"
import { setPrefs } from "@/lib/docs"
import { DETAILS, type Details } from "@/lib/details"
import { get } from "@/lib/store"
import { close, Labelled, Modal } from "./modal"

export function DetailsDialog() {
  const [d, setD] = useState<Details>(get().prefs.details)
  const save = () => {
    setPrefs({ details: Object.fromEntries(Object.entries(d).map(([k, v]) => [k, v.trim()]).filter(([, v]) => v)) })
    close()
  }
  return (
    <Modal title="My Details" width={560} action="Save" onAction={save}>
      <FieldDescription>These fill in forms for you. They are kept in Feiye's settings on this PC, are not encrypted and are never sent anywhere, so leave out passwords, card and Social Security numbers.</FieldDescription>
      <div className="grid grid-cols-2 gap-4">
        {DETAILS.map(([k, label]) => <Labelled key={k} label={label}><TextInput aria-label={label} value={d[k] ?? ""} onChange={(e) => setD({ ...d, [k]: e.target.value })} /></Labelled>)}
      </div>
    </Modal>
  )
}
