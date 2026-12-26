import { useEffect } from "react"
import { Boundary } from "@/components/boundary"
import { Toaster } from "@/components/ui/sonner"
import { TooltipProvider } from "@/components/ui/tooltip"
import { Dialogs } from "@/dialogs"
import { useStore, useTab } from "@/lib/store"
import { closeTabs } from "@/lib/docs"
import { host } from "@/lib/host"
import { useDark } from "@/lib/theme"
import { LeftPanel } from "@/panels/left"
import { RightPanel } from "@/panels/right"
import { LeftRail, RightRail } from "@/shell/rails"
import { StatusBar } from "@/shell/status-bar"
import { TabBar } from "@/shell/tab-bar"
import { TitleBar } from "@/shell/title-bar"
import { Toolbar } from "@/shell/toolbar"
import { Welcome } from "@/shell/welcome"
import { CompareView } from "@/tools/compare-view"
import { OrganizeView } from "@/tools/organize-view"
import { Viewer } from "@/viewer/viewer"

export function App() {
  const tab = useTab()
  const reading = useStore((s) => s.reading)
  const fullscreen = useStore((s) => s.fullscreen)
  const dark = useDark()
  // Moving between two panes must not rebuild them.
  const split = useStore((s) => !!s.split)
  const right = useStore((s) => s.prefs.right)
  const left = useStore((s) => s.prefs.left)

  useEffect(() => {
    document.documentElement.classList.toggle("dark", dark)
  }, [dark])
  useEffect(() => {
    host.setTitle(tab ? `${tab.doc.dirty ? "• " : ""}${tab.doc.name} - Feiye` : "Feiye")
  }, [tab?.doc.name, tab?.doc.dirty, tab])

  return (
    <TooltipProvider delayDuration={400}>
      <div className="flex h-full flex-col">
        {!fullscreen && <TitleBar />}
        {!reading && <TabBar />}
        {!tab ? (
          <Welcome />
        ) : (
          <Boundary key={split ? "split" : tab.id} onClose={() => void closeTabs([tab.id])}>
            {!reading && <Toolbar tab={tab} />}
            <div className="flex min-h-0 flex-1">
              {!reading && <LeftRail />}
              {!reading && left && <LeftPanel tab={tab} panel={left} />}
              <main className="min-w-0 flex-1">
                {right === "pages" && !reading ? <OrganizeView tab={tab} /> : right === "compare" && !reading ? <CompareView tab={tab} /> : <Viewer />}
              </main>
              {!reading && right && <RightPanel tab={tab} panel={right} />}
              {!reading && <RightRail />}
            </div>
            {!reading && <StatusBar tab={tab} />}
          </Boundary>
        )}
      </div>
      <Dialogs />
      <Toaster theme={dark ? "dark" : "light"} position="bottom-center" />
    </TooltipProvider>
  )
}
