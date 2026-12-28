/** The two ends of a side panel. */
import { X } from "lucide-react"
import { IconButton } from "@/components/parts"

export function PanelHeader({ title, onClose }: { title: string; onClose: () => void }) {
  return (
    <header className="flex h-[var(--bar)] shrink-0 items-center justify-between border-b pr-1 pl-4">
      <h2 className="text-xs font-medium">{title}</h2>
      <IconButton icon={X} label="Close Panel" onClick={onClose} />
    </header>
  )
}
export const PanelFooter = ({ children }: { children: React.ReactNode }) => <footer className="flex shrink-0 gap-1 border-t p-4">{children}</footer>
