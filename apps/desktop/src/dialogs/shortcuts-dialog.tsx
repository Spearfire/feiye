import { Plus, RotateCcw, Search, TriangleAlert, X } from "lucide-react"
import { useEffect, useState } from "react"
import { Check, IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { InputGroup, InputGroupAddon, InputGroupInput } from "@/components/ui/input-group"
import { actions, byId, type Action } from "@/lib/actions"
import { setPrefs } from "@/lib/docs"
import { assign, chord, clashes, isFixed, isPlain, keysOf, written } from "@/lib/shortcuts"
import { useStore } from "@/lib/store"
import { cn } from "@/lib/utils"
import { Modal } from "./modal"

const name = (a: Action) => a.label.replace("…", "")
const named = (list: Action[]) => [...new Set(list.map((a) => `“${name(a)}”`))].join(" and ")

export function ShortcutsDialog() {
  const own = useStore((s) => s.prefs.shortcuts)
  const single = useStore((s) => s.prefs.single_keys)
  const [find, setFind] = useState("")
  // `old` is the key being replaced, or null for one more.
  const [asking, setAsking] = useState<{ id: string; old: string | null } | null>(null)
  const [note, setNote] = useState<{ id: string; text: string; keys?: string[] } | null>(null)

  const propose = (id: string, keys: string[]) => {
    const taken = clashes(id, keys, own).filter(([c]) => !keysOf(id, own).includes(c))
    if (!taken.length) return setPrefs({ shortcuts: assign(own, id, keys) })
    setNote({ id, keys, text: `${[...new Set(taken.map(([c]) => written(c)))].join(" and ")} is already used by ${named(taken.map(([, a]) => a))}.` })
  }
  const start = (id: string, old: string | null) => {
    setNote(null)
    setAsking(asking?.id === id && asking.old === old ? null : { id, old })
  }
  useEffect(() => {
    if (!asking) return
    const { id, old } = asking
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Tab" && !e.ctrlKey || (e.target as Element).closest("[data-remove]")) return
      e.preventDefault()
      e.stopImmediatePropagation()
      const c = chord(e)
      if (!c) return
      setAsking(null)
      if (c === "Escape") return
      if (isFixed(c)) return setNote({ id, text: `${written(c)} always does the same thing and can't be used.` })
      const keys = keysOf(id, own)
      propose(id, [...new Set(old == null ? [...keys, c] : keys.map((k) => (k === old ? c : k)))])
    }
    addEventListener("keydown", onKey, true)
    return () => removeEventListener("keydown", onKey, true)
  }, [asking, own])

  const words = find.toLowerCase().split(/\s+/).filter(Boolean)
  const list = actions.filter((a) => {
    const text = [name(a), a.group, a.words, ...keysOf(a.id, own).map(written)].join(" ").toLowerCase()
    return words.every((w) => text.includes(w))
  })
  const row = (a: Action) => {
    const keys = keysOf(a.id, own)
    const twice = clashes(a.id, keys, own)
    const mine = note?.id === a.id ? note : null
    const warning = mine?.text ?? (twice.length ? `Also used by ${named(twice.map(([, b]) => b))}.` : null)
    const button = (c: string | null) => {
      const now = asking?.id === a.id && asking.old === c
      return (
        <Button key={c ?? "+"} type="button" size={c == null && !now ? "icon-sm" : "sm"} variant={now ? "default" : c == null ? "ghost" : "outline"} aria-pressed={now}
          aria-label={now ? "Press the New Keys" : c == null ? `Add a Shortcut for ${name(a)}` : `Change ${written(c)} for ${name(a)}`} title={c == null ? "Add a Shortcut" : isPlain(c) && !single ? "Single letters are turned off" : "Change"}
          className={cn((c != null || now) && "w-words min-w-8", c != null && isPlain(c) && !single && !now && "opacity-50")} onClick={() => start(a.id, c)}>
          {now ? "Press Keys…" : c == null ? <Plus /> : written(c)}
        </Button>
      )
    }
    return (
      <div key={a.id} role="group" aria-label={name(a)}>
        <div className="flex h-8 items-center gap-1 text-xs/relaxed">
          <span className="mr-auto truncate">{name(a)}</span>
          {own[a.id] && <IconButton type="button" icon={RotateCcw} label="Back to the Original" className="size-6" onClick={() => (setNote(null), setAsking(null), propose(a.id, byId[a.id].keys ?? []))} />}
          {keys.map(button)}
          {asking?.id === a.id && asking.old != null
            ? <IconButton type="button" icon={X} label="Remove Shortcut" className="size-6" data-remove onClick={() => (setAsking(null), setPrefs({ shortcuts: assign(own, a.id, keys.filter((k) => k !== asking.old)) }))} />
            : button(null)}
        </div>
        {warning && (
          <div role="alert" ref={mine ? (e) => e?.scrollIntoView({ block: "nearest" }) : undefined} className="text-destructive flex min-h-8 items-center gap-2 text-xs/relaxed">
            <TriangleAlert className="size-4 shrink-0" />
            <span className="mr-auto">{warning}</span>
            {mine?.keys && <Button type="button" size="sm" variant="outline" className="text-foreground w-words" onClick={() => (setNote(null), setPrefs({ shortcuts: assign(own, a.id, mine.keys!) }))}>Use It Here</Button>}
            {mine && <Button type="button" size="sm" variant="ghost" className="text-foreground w-words" onClick={() => setNote(null)}>{mine.keys ? "Cancel" : "OK"}</Button>}
          </div>
        )}
      </div>
    )
  }
  return (
    <Modal title="Keyboard Shortcuts" width={560}>
      <div className="bg-popover sticky top-0 z-10 -my-2 flex items-center gap-2 py-2">
        <InputGroup>
          <InputGroupAddon><Search /></InputGroupAddon>
          <InputGroupInput aria-label="Find a Shortcut" placeholder="Find a Command or Its Keys" value={find} onFocus={() => setAsking(null)} onChange={(e) => setFind(e.target.value)} />
        </InputGroup>
        <Button type="button" variant="outline" className="w-28" disabled={!Object.keys(own).length} onClick={() => (setNote(null), setAsking(null), setPrefs({ shortcuts: {} }))}>Restore All</Button>
      </div>
      <Check label="Pick Tools with Single Letters" checked={single} onChange={(single_keys) => setPrefs({ single_keys })} />
      {[...new Set(list.map((a) => a.group))].map((g) => (
        <section key={g}>
          <h3 className="mb-1 text-xs/relaxed font-semibold">{g}</h3>
          {list.filter((a) => a.group === g).map(row)}
        </section>
      ))}
      {!list.length && <p className="text-muted-foreground text-xs/relaxed">No command matches.</p>}
    </Modal>
  )
}
