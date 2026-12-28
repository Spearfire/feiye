import { X } from "lucide-react"
import { useEffect } from "react"
import { Boundary } from "@/components/boundary"
import { Button } from "@/components/ui/button"
import { Kbd } from "@/components/ui/kbd"
import { Toaster } from "@/components/ui/sonner"
import { TooltipProvider } from "@/components/ui/tooltip"
import { Dialogs } from "@/dialogs"
import { leaveReading } from "@/lib/actions"
import { useStore, useTab } from "@/lib/store"
import { closeTabs } from "@/lib/docs"
import { host } from "@/lib/host"
import { useDark } from "@/lib/theme"
import { LeftPanel } from "@/panels/left"
import { RightPanel } from "@/panels/right"
import { HistoryPane } from "@/shell/history-pane"
import { LeftRail, RightRail } from "@/shell/rails"
import { StatusBar } from "@/shell/status-bar"
import { TabBar } from "@/shell/tab-bar"
import { TitleBar } from "@/shell/title-bar"
import { Toolbar } from "@/shell/toolbar"
import { Welcome } from "@/shell/welcome"
import { useComparison } from "@/tools/compare"
import { CompareView } from "@/tools/compare-view"
import { OrganizeView } from "@/tools/organize-view"
import { Viewer } from "@/viewer/viewer"

/** The way out of read mode and full screen, always in sight. */
function LeaveReading() {
  const fullscreen = useStore((s) => s.fullscreen)
  return (
    <div className="centre-line pointer-events-none absolute inset-x-0 top-3 z-20 [--mid:192px]">
      <Button variant="outline" className="bg-popover! pointer-events-auto col-start-2 w-full shadow-md" onClick={() => void leaveReading()}>
        <X />{fullscreen ? "Exit Full Screen" : "Exit Read Mode"}<Kbd>Esc</Kbd>
      </Button>
    </div>
  )
}

/** The open document with everything around it. Kept apart from the window, which need not follow every step of scrolling. */
function Desk() {
  const tab = useTab()
  const reading = useStore((s) => s.reading)
  const right = useStore((s) => s.prefs.right)
  const left = useStore((s) => s.prefs.left)
  const status = useStore((s) => s.prefs.status_bar)
  const history = useStore((s) => s.prefs.history)
  const pair = useComparison(tab)
  const comparing = right === "compare" && !!pair
  if (!tab) return null
  return (
    <>
      {!reading && <Toolbar tab={tab} />}
      <div className="flex min-h-0 flex-1">
        {!reading && <LeftRail />}
        {!reading && left && <LeftPanel tab={tab} panel={left} />}
        <main className="relative min-w-0 flex-1">
          {reading && <LeaveReading />}
          {right === "pages" && !reading ? <OrganizeView tab={tab} /> : comparing && !reading ? <CompareView tab={tab} pair={pair} /> : <Viewer />}
          {history && !reading && !comparing && <HistoryPane tab={tab} />}
        </main>
        {!reading && right && <RightPanel tab={tab} panel={right} />}
        {!reading && <RightRail />}
      </div>
      {!reading && status && <StatusBar tab={tab} />}
    </>
  )
}

export function App() {
  const active = useStore((s) => (s.tabs.some((t) => t.id === s.active) ? s.active : null))
  const reading = useStore((s) => s.reading)
  const fullscreen = useStore((s) => s.fullscreen)
  const status = useStore((s) => s.prefs.status_bar)
  const dark = useDark()
  // Moving between two panes must not rebuild them.
  const split = useStore((s) => !!s.split)

  useEffect(() => {
    document.documentElement.classList.toggle("dark", dark)
  }, [dark])
  const colors = useStore((s) => s.prefs.colors)
  useEffect(() => {
    const s = document.documentElement.style
    for (const [name, c] of [["--text-mark", colors.text], ["--frame", colors.frame], ["--field-tint", colors.fields], ["--hit-mark", colors.hits]]) s.setProperty(name, c)
  }, [colors])
  const title = useStore((s) => {
    const doc = s.tabs.find((t) => t.id === s.active)?.doc
    return doc ? `${doc.dirty ? "• " : ""}${doc.name} - Feiye` : "Feiye"
  })
  useEffect(() => host.setTitle(title), [title])

  return (
    <TooltipProvider delayDuration={400}>
      <div className="flex h-full flex-col">
        {!fullscreen && <TitleBar />}
        {!reading && <TabBar />}
        {active == null ? (
          <Welcome />
        ) : (
          <Boundary key={split ? "split" : active} onClose={() => void closeTabs([active])}><Desk /></Boundary>
        )}
      </div>
      <Dialogs />
      <Toaster theme={dark ? "dark" : "light"} position="bottom-center" expand offset={{ bottom: active != null && !reading && status ? "calc(var(--status) + 16px)" : 16 }} />
    </TooltipProvider>
  )
}
