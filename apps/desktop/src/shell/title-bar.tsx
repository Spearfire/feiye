import { Minus, Moon, Search, Settings, Square, Sun, X } from "lucide-react"
import { useEffect, useState } from "react"
import { Mark } from "@/components/mark"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Kbd } from "@/components/ui/kbd"
import {
  Menubar, MenubarCheckboxItem, MenubarContent, MenubarItem, MenubarMenu, MenubarSeparator, MenubarShortcut, MenubarTrigger,
} from "@/components/ui/menubar"
import { actions, isEnabled, runAction, type Action } from "@/lib/actions"
import { setPrefs } from "@/lib/docs"
import { host } from "@/lib/host"
import { useDark } from "@/lib/theme"
import { cn } from "@/lib/utils"

const GROUPS: Action["group"][] = ["File", "Edit", "View", "Go", "Tools", "Document", "Help"]
const drag = { "data-tauri-drag-region": true }

/** The window's own frame: menus left, command search on the centre line, window buttons right. */
export function TitleBar() {
  return (
    <header {...drag} className="bg-sidebar grid h-[var(--title)] shrink-0 grid-cols-[1fr_auto_1fr] items-center border-b" data-bar="title">
      <div {...drag} className="flex items-center">
        <span {...drag} className="flex w-[var(--rail)] justify-center"><Mark className="pointer-events-none size-5" /></span>
        <Menubar className="h-7 gap-0 border-0 bg-transparent p-0">
          {GROUPS.map((g) => (
            <MenubarMenu key={g}>
              <MenubarTrigger className="text-muted-foreground aria-expanded:text-foreground">{g}</MenubarTrigger>
              <MenubarContent className="max-h-[calc(100vh-4rem)] w-68 overflow-y-auto">
                {actions.filter((a) => a.group === g).map((a) => <Entry key={a.id} a={a} />)}
              </MenubarContent>
            </MenubarMenu>
          ))}
        </Menubar>
      </div>
      <Button variant="secondary" className="text-muted-foreground w-56 justify-start font-normal lg:w-72" onClick={() => runAction("help.palette")}>
        <Search />
        <span className="flex-1 text-left">Search commands</span>
        <Kbd>Ctrl K</Kbd>
      </Button>
      <div {...drag} className="flex h-full items-center justify-end gap-1">
        <ThemeToggle />
        <IconButton icon={Settings} label="Settings" keys="Ctrl+," onClick={() => runAction("edit.settings")} />
        <WindowButtons />
      </div>
    </header>
  )
}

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
        <MenubarCheckboxItem checked={a.checked()} disabled={!isEnabled(a)} onCheckedChange={run}>{body}</MenubarCheckboxItem>
      ) : (
        <MenubarItem inset disabled={!isEnabled(a)} onSelect={run}>{body}</MenubarItem>
      )}
    </>
  )
}

/** One click between light and dark. "Match Windows" stays available in Settings. */
export function ThemeToggle() {
  const dark = useDark()
  return <IconButton icon={dark ? Sun : Moon} label={dark ? "Light mode" : "Dark mode"} onClick={() => setPrefs({ theme: dark ? "light" : "dark" })} />
}

const windowButton = "h-full w-11 rounded-none"
function WindowButtons() {
  const [maximized, setMaximized] = useState(false)
  useEffect(() => host.window.onMaximized(setMaximized), [])
  return (
    <div className="flex h-full">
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
