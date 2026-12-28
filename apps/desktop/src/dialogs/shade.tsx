import { useEffect, useState } from "react"
import { useStore } from "@/lib/store"
import { cn } from "@/lib/utils"

const LINGER = 120

export function Shade() {
  const wanted = useStore((s) => !!(s.dialog || s.ask))
  const [on, setOn] = useState(false)
  useEffect(() => {
    if (wanted) setOn(true)
    const id = setTimeout(() => {
      document.body.toggleAttribute("data-shaded", wanted)
      if (!wanted) setOn(false)
    }, LINGER)
    return () => clearTimeout(id)
  }, [wanted])
  return <div data-shade aria-hidden className={cn("pointer-events-none fixed inset-0 isolate z-50 bg-black/80 transition-opacity duration-100 supports-backdrop-filter:backdrop-blur-xs", !on && "opacity-0")} />
}
