import { useEffect, useState } from "react"
import { useStore } from "@/lib/store"
import { cn } from "@/lib/utils"

/** Long enough for a password to be tried, or for one dialog to make way for the next. */
const LINGER = 120

/** Dims the document behind dialogs. One for all of them: it neither blinks nor starts over between two. */
export function Shade() {
  const wanted = useStore((s) => !!(s.dialog || s.ask))
  const [on, setOn] = useState(false)
  useEffect(() => {
    if (wanted) setOn(true)
    // Only the first dialog arrives with a movement.
    const id = setTimeout(() => {
      document.body.toggleAttribute("data-shaded", wanted)
      if (!wanted) setOn(false)
    }, LINGER)
    return () => clearTimeout(id)
  }, [wanted])
  return <div data-shade aria-hidden className={cn("pointer-events-none fixed inset-0 isolate z-50 bg-black/80 transition-opacity duration-100 supports-backdrop-filter:backdrop-blur-xs", !on && "opacity-0")} />
}
