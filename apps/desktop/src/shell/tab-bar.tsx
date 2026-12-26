import { Menu, Plus, X } from "lucide-react"
import { Fragment } from "react"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuShortcut, DropdownMenuSub,
  DropdownMenuSubContent, DropdownMenuSubTrigger, DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { actions, isEnabled, runAction, type Action } from "@/lib/actions"
import { closeTabs, openFiles } from "@/lib/docs"
import { set, useStore } from "@/lib/store"
import { cn } from "@/lib/utils"

const GROUPS: Action["group"][] = ["File", "Edit", "View", "Go", "Tools", "Document", "Help"]

export function MainMenu() {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon-sm" aria-label="Menu" className="mx-auto">
          <Menu />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-52">
        {GROUPS.map((g) => (
          <Fragment key={g}>
            {g === "Help" && <DropdownMenuSeparator />}
            <DropdownMenuSub>
              <DropdownMenuSubTrigger>{g}</DropdownMenuSubTrigger>
              <DropdownMenuSubContent className="max-h-[80vh] w-72 overflow-y-auto">
                {actions.filter((a) => a.group === g).map((a) => <MenuEntry key={a.id} a={a} />)}
              </DropdownMenuSubContent>
            </DropdownMenuSub>
          </Fragment>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
function MenuEntry({ a }: { a: Action }) {
  const body = (
    <>
      {a.label}
      {(a.keys ?? a.letter) && <DropdownMenuShortcut>{a.keys?.[0] ?? a.letter!.toUpperCase()}</DropdownMenuShortcut>}
    </>
  )
  // Dialogs must open after the menu has returned focus.
  const run = () => setTimeout(() => runAction(a.id))
  return a.checked ? (
    <DropdownMenuCheckboxItem checked={a.checked()} disabled={!isEnabled(a)} onCheckedChange={run}>{body}</DropdownMenuCheckboxItem>
  ) : (
    <DropdownMenuItem inset disabled={!isEnabled(a)} onSelect={run}>{body}</DropdownMenuItem>
  )
}

export function TabBar() {
  const tabs = useStore((s) => s.tabs)
  const active = useStore((s) => s.active)
  return (
    <header className="bg-muted/60 flex h-[var(--bar)] shrink-0 items-center border-b" data-bar="tabs">
      <div className="flex w-[var(--rail)] shrink-0 justify-center">
        <MainMenu />
      </div>
      <div role="tablist" aria-label="Open documents" className="flex h-full min-w-0 flex-1 items-end justify-start gap-1 overflow-x-auto [scrollbar-width:none]">
        {tabs.map((t) => {
          const on = t.id === active
          return (
            <div
              key={t.id}
              role="tab"
              tabIndex={0}
              aria-selected={on}
              title={t.doc.path ?? t.doc.name}
              onClick={() => set({ active: t.id, editing: null })}
              onKeyDown={(e) => e.key === "Enter" && set({ active: t.id })}
              onAuxClick={(e) => e.button === 1 && void closeTabs([t.id])}
              className={cn(
                "group relative flex h-9 w-52 min-w-28 shrink items-center rounded-t-lg border border-b-0 border-transparent pr-1 pl-3 text-[13px] outline-none focus-visible:ring-2 focus-visible:ring-ring",
                on ? "bg-background border-border after:bg-background after:absolute after:inset-x-0 after:-bottom-px after:h-px" : "text-muted-foreground hover:bg-accent",
              )}
            >
              <span className="min-w-0 flex-1 truncate">{t.doc.name}</span>
              <Button
                variant="ghost" size="icon-xs" aria-label={`Close ${t.doc.name}`}
                className="relative"
                onClick={(e) => {
                  e.stopPropagation()
                  void closeTabs([t.id])
                }}
              >
                {t.doc.dirty && <span className="bg-primary absolute size-2 rounded-full group-hover:opacity-0" title="Unsaved changes" />}
                <X className={cn("opacity-0 group-hover:opacity-100", on && !t.doc.dirty && "opacity-60")} />
              </Button>
            </div>
          )
        })}
      </div>
      <div className="flex w-[var(--rail)] shrink-0 justify-center">
        <IconButton icon={Plus} label="Open" keys="Ctrl+O" onClick={() => void openFiles()} />
      </div>
    </header>
  )
}
