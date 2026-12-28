import { GlobeLock, Minus, Moon, Search, Settings, Square, Sun, X } from "lucide-react"
import { memo, useEffect, useState } from "react"
import { Logo } from "@/components/logo"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Kbd } from "@/components/ui/kbd"
import {
  Menubar, MenubarCheckboxItem, MenubarContent, MenubarItem, MenubarMenu, MenubarSeparator, MenubarShortcut, MenubarTrigger,
} from "@/components/ui/menubar"
import { actions, isEnabled, runAction, type Action } from "@/lib/actions"
import { setPrefs } from "@/lib/docs"
import { host } from "@/lib/host"
import { useStore } from "@/lib/store"
import { useDark } from "@/lib/theme"
import { cn } from "@/lib/utils"

const GROUPS: Action["group"][] = ["File", "Edit", "View", "Go", "Tools", "Document", "Settings", "Help"]
const drag = { "data-tauri-drag-region": true }

/** The window's own frame: menus left, command search on the centre line, window buttons right. */
export const TitleBar = memo(function TitleBar() {
  const palette = useStore((s) => s.prefs.palette)
  const themes = useStore((s) => s.prefs.theme_button)
  return (
    <header {...drag} className="bg-sidebar centre-line h-[var(--bar)] shrink-0 border-b [--mid:28px] min-[1152px]:[--mid:192px] xl:[--mid:288px]" data-bar="title">
      <div {...drag} className="flex min-w-0 items-center">
        {/* Above the icons of the bar at the left. */}
        <span {...drag} className="flex w-11 shrink-0 justify-center"><Logo className="pointer-events-none size-5" /></span>
        <Menubar className="h-7 gap-0 border-0 bg-transparent p-0">
          {GROUPS.map((g) => (
            <MenubarMenu key={g}>
              {/* Menus open with a click. Passing over the others must not open them. */}
              <MenubarTrigger onPointerEnter={(e) => e.preventDefault()} className="w-words h-7 justify-center py-0 max-[1023px]:px-1.5 text-muted-foreground aria-expanded:text-foreground focus-visible:bg-muted">{g}</MenubarTrigger>
              <MenubarContent className="max-h-[calc(100vh-4rem)] w-80 overflow-y-auto">
                {actions.filter((a) => a.group === g).map((a) => <Entry key={a.id} a={a} />)}
              </MenubarContent>
            </MenubarMenu>
          ))}
        </Menubar>
      </div>
      {!palette ? <div {...drag} data-center /> : <Button variant="outline" className="w-full justify-start font-normal max-[1151px]:justify-center max-[1151px]:px-0" aria-label="Search Commands" data-center onClick={() => runAction("help.palette")}>
        <Search />
        <span className="flex-1 text-left max-[1151px]:hidden">Search Commands</span>
        <Kbd className="max-[1151px]:hidden">Ctrl K</Kbd>
      </Button>}
      <div {...drag} className="flex h-full items-center justify-end gap-1">
        <Lockdown />
        {themes && <ThemeToggle />}
        <IconButton icon={Settings} label="Settings" keys="Ctrl+," onClick={() => runAction("settings.open")} />
        <WindowButtons />
      </div>
    </header>
  )
})

function Entry({ a }: { a: Action }) {
  const body = (
    <>
      {a.label}
      {(a.keys ?? a.letter) && <MenubarShortcut>{a.keys?.[0] ?? a.letter!.toUpperCase()}</MenubarShortcut>}
    </>
  )
  // Dialogs must open after the menu has returned focus.
  const run = () => setTimeout(() => runAction(a.id))
  return (
    <>
      {a.divide && <MenubarSeparator />}
      {a.checked ? (
        <MenubarCheckboxItem className="data-disabled:opacity-50" checked={a.checked()} disabled={!isEnabled(a)} onCheckedChange={run}>{body}</MenubarCheckboxItem>
      ) : (
        <MenubarItem inset disabled={!isEnabled(a)} onSelect={run}>{body}</MenubarItem>
      )}
    </>
  )
}

/** Only there while Feiye is kept off the internet. */
function Lockdown() {
  const on = useStore((s) => s.prefs.lockdown)
  return on && <IconButton icon={GlobeLock} label="Lockdown is on" onClick={() => runAction("settings.lockdown")} />
}

/** One click between light and dark. "Match Windows" stays available in Settings. */
function ThemeToggle() {
  const dark = useDark()
  return <IconButton icon={dark ? Sun : Moon} label={dark ? "Light Mode" : "Dark Mode"} onClick={() => setPrefs({ theme: dark ? "light" : "dark" })} />
}

const windowButton = "h-full w-11 rounded-none"
function WindowButtons() {
  const [maximized, setMaximized] = useState(false)
  useEffect(() => host.window.onMaximized(setMaximized), [])
  return (
    <div className="ml-1 flex h-full" data-window-buttons>
      <Button variant="ghost" aria-label="Minimize" className={windowButton} onClick={() => host.window.minimize()}><Minus /></Button>
      <Button variant="ghost" aria-label={maximized ? "Restore" : "Maximize"} className={windowButton} onClick={() => host.window.toggleMaximize()}>
        {maximized ? <Restore /> : <Square className="size-3!" />}
      </Button>
      <Button variant="ghost" aria-label="Close" className={cn(windowButton, "hover:bg-[#c42b1c]! hover:text-white")} onClick={() => host.window.close()}><X /></Button>
    </div>
  )
}
const Restore = () => (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" aria-hidden><path d="M8 8V4h12v12h-4M4 8h12v12H4z" /></svg>
)
