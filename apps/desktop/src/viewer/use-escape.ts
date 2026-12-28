import { useEffect } from "react"
import { onEscape } from "@/lib/utils"

export function useEscape(active: boolean, cancel: () => void) {
  useEffect(() => (active ? onEscape(cancel) : undefined), [active])
}