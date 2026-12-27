import { useEffect } from "react"
import { onEscape } from "@/lib/utils"

/** Escape gives up what is being dragged and does nothing else. */
export function useEscape(active: boolean, cancel: () => void) {
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => (active ? onEscape(cancel) : undefined), [active])
}