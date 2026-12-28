import { useRef } from "react"
import { Button } from "@/components/ui/button"
import { Progress } from "@/components/ui/progress"
import { call } from "@/lib/host"
import { useStore } from "@/lib/store"

export function JobNotice({ id }: { id: string }) {
  const job = useStore((s) => s.jobs.find((j) => j.id === id))
  const last = useRef(job)
  last.current = job ?? last.current
  if (!last.current) return null
  const { label, done, total } = last.current
  return (
    <div className="flex items-center gap-4" data-job>
      <div className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_auto] gap-x-2 gap-y-1">
        <span className="truncate">{label}</span>
        {total > 0 && <span className="text-muted-foreground tabular-nums">{Math.floor((done / total) * 100)}%</span>}
        <Progress className="col-span-2" aria-label={label} data-waiting={total ? undefined : ""} value={(done / total) * 100} />
      </div>
      {total > 0 && <Button variant="outline" size="sm" className="w-words" disabled={!job} onClick={() => void call("job.cancel", { id })}>Cancel</Button>}
    </div>
  )
}
