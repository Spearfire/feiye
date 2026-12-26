import { useEffect, useState } from "react"
import { useStore } from "./store"

const night = () => matchMedia("(prefers-color-scheme: dark)")
export const isDark = (theme: "system" | "light" | "dark") => (theme === "system" ? night().matches : theme === "dark")

/** Whether the interface is dark right now, following Windows when asked to. */
export function useDark() {
  const theme = useStore((s) => s.prefs.theme)
  const [system, setSystem] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches)
  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)")
    const update = () => setSystem(media.matches)
    media.addEventListener("change", update)
    return () => media.removeEventListener("change", update)
  }, [])
  return theme === "system" ? system : theme === "dark"
}
