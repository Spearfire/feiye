import { Check } from "@/components/parts"
import { setPrefs } from "@/lib/docs"
import { useStore } from "@/lib/store"

/** In the notice about an update. The same setting as "Get Updates Automatically", the other way round. */
export function QuietUpdates() {
  const on = useStore((s) => s.prefs.update_check)
  return <Check label="Don't Show Again" checked={!on} onChange={(quiet) => setPrefs({ update_check: !quiet })} />
}
