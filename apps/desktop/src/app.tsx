import { useEffect } from "react"
import { Toaster } from "@/components/ui/sonner"
import { TooltipProvider } from "@/components/ui/tooltip"
import { Dialogs } from "@/dialogs"
import { useStore, useTab } from "@/lib/store"
import { host } from "@/lib/host"
import { LeftPanel } from "@/panels/left"
import { RightPanel } from "@/panels/right"
import { LeftRail, RightRail } from "@/shell/rails"
import { StatusBar } from "@/shell/status-bar"
import { TabBar } from "@/shell/tab-bar"
import { Toolbar } from "@/shell/toolbar"
import { Welcome } from "@/shell/welcome"
import { CompareView } from "@/tools/compare-view"
import { OrganizeView } from "@/tools/organize-view"
import { Viewer } from "@/viewer/viewer"

export function App() {
  const tab = useTab()
  const reading = useStore((s) => s.reading)
  const theme = useStore((s) => s.prefs.theme)
  const right = useStore((s) => s.prefs.right)
  const left = useStore((s) => s.prefs.left)

  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)")
    const apply = () => document.documentElement.classList.toggle("dark", theme === "dark" || (theme === "system" && media.matches))
    apply()
    media.addEventListener("change", apply)
    return () => media.removeEventListener("change", apply)
  }, [theme])
  useEffect(() => {
    host.setTitle(tab ? `${tab.doc.dirty ? "• " : ""}${tab.doc.name} - Song PDF Viewer` : "Song PDF Viewer")
  }, [tab?.doc.name, tab?.doc.dirty, tab])

  return (
    <TooltipProvider delayDuration={400}>
      <div className="flex h-full flex-col">
        {!reading && <TabBar />}
        {!tab ? (
          <Welcome />
        ) : (
          <>
            {!reading && <Toolbar tab={tab} />}
            <div className="flex min-h-0 flex-1">
              {!reading && <LeftRail />}
              {!reading && left && <LeftPanel tab={tab} panel={left} />}
              <main className="min-w-0 flex-1">
                {tab.organize && !reading ? <OrganizeView tab={tab} /> : right === "compare" && !reading ? <CompareView tab={tab} /> : <Viewer />}
              </main>
              {!reading && right && <RightPanel tab={tab} panel={right} />}
              {!reading && <RightRail />}
            </div>
            {!reading && <StatusBar tab={tab} />}
          </>
        )}
      </div>
      <Dialogs />
      <Toaster theme={theme} position="bottom-center" />
    </TooltipProvider>
  )
}
