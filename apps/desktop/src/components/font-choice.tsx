import { Bold, ChevronDown, Italic } from "lucide-react"
import { useState } from "react"
import { IconButton } from "@/components/parts"
import { Button } from "@/components/ui/button"
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import { cssFont, GENERIC, stylesOf, useTypefaces } from "@/lib/fonts"
import type { Font } from "@/lib/types"

export function FontChoice({ value, onChange }: { value: string; onChange: (family: string) => void }) {
  const [open, setOpen] = useState(false)
  const all = useTypefaces()
  const groups: [string, string[]][] = [
    ["Included with Feiye", all.filter((t) => t.bundled).map((t) => t.name)],
    ["Standard", Object.keys(GENERIC)],
    ["On This PC", all.filter((t) => !t.bundled).map((t) => t.name)],
  ]
  const label = (family: string) => GENERIC[family]?.[0] ?? family
  return (
    <Popover modal open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button type="button" variant="outline" role="combobox" aria-expanded={open} aria-label="Font" className="w-full justify-between font-normal">
          <span className="truncate">{label(value)}</span>
          <ChevronDown className="text-muted-foreground" />
        </Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-60 p-0">
        <Command defaultValue={label(value)}>
          <CommandInput placeholder="Find a Font" />
          <CommandList>
            <CommandEmpty>No Fonts Found</CommandEmpty>
            {groups.map(([title, families]) => !!families.length && (
              <CommandGroup key={title} heading={title}>
                {families.map((family) => (
                  <CommandItem key={family} value={label(family)} data-checked={family === value} className="[content-visibility:auto] [contain-intrinsic-size:auto_32px]" onSelect={() => (setOpen(false), onChange(family))}>
                    <span className="block h-5 min-w-0 truncate text-sm leading-5" style={cssFont(all, { family, bold: false, italic: false })}>{label(family)}</span>
                  </CommandItem>
                ))}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  )
}

export function BoldItalic({ font, onChange }: { font: Font; onChange: (f: Font) => void }) {
  const has = stylesOf(useTypefaces(), font.family)
  return (
    <>
      <IconButton icon={Bold} label="Bold" disabled={!has.bold} pressed={font.bold && has.bold} onClick={() => onChange({ ...font, bold: !font.bold })} />
      <IconButton icon={Italic} label="Italic" disabled={!has.italic} pressed={font.italic && has.italic} onClick={() => onChange({ ...font, italic: !font.italic })} />
    </>
  )
}
