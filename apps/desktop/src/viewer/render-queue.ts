import { host } from "@/lib/host"

export interface Look {
  page: number
  scale: number
  turns: number
  tile?: readonly [number, number, number, number]
  annotations: boolean
}
type Args = Look & { doc: number }
interface Request {
  key: string
  args: Args
  priority: number
  resolve: (b: ArrayBuffer | null) => void
}

const PARALLEL = 4
const PARALLEL_LATER = 2
export const LATER = 5
const CACHE_BYTES = 64 << 20

const waiting = new Map<string, Request>()
const cache = new Map<string, ArrayBuffer>()
let cached = 0
let running = 0
let urgent = 0
let later = 0
let planned = false

function plan() {
  if (planned) return
  planned = true
  queueMicrotask(() => {
    planned = false
    pump()
  })
}
function pump() {
  while (running < PARALLEL && waiting.size) {
    let next: Request | null = null
    for (const r of waiting.values()) if (!next || r.priority < next.priority) next = r
    const now = next!.priority <= 0
    const slow = next!.priority >= LATER
    if ((!now && urgent) || (slow && later >= PARALLEL_LATER)) return
    waiting.delete(next!.key)
    running++
    if (now) urgent++
    if (slow) later++
    void run(next!).finally(() => {
      running--
      if (now) urgent--
      if (slow) later--
      pump()
    })
  }
}
async function run(r: Request) {
  try {
    const buf = await host.bytes("page.render", { ...r.args, packed: true })
    remember(r.key, buf)
    r.resolve(buf)
  } catch {
    r.resolve(null)
  }
}
function remember(key: string, buf: ArrayBuffer) {
  cached += buf.byteLength - (cache.get(key)?.byteLength ?? 0)
  cache.set(key, buf)
  for (const [k, b] of cache) {
    if (cached <= CACHE_BYTES || k === key) break
    cache.delete(k)
    cached -= b.byteLength
  }
}

export interface Ticket {
  picture: Promise<ArrayBuffer | null>
  cancel(): void
  rank(priority: number): void
}
const keyOf = (revision: number, a: Args) => [a.doc, revision, a.page, a.scale.toFixed(4), a.turns, a.tile ?? "", a.annotations].join(":")

export function pictureNow(revision: number, args: Args): ArrayBuffer | null {
  const key = keyOf(revision, args)
  const hit = cache.get(key)
  if (!hit) return null
  cache.delete(key)
  cache.set(key, hit)
  return hit
}
export function requestRender(revision: number, args: Args, priority: number): Ticket {
  const hit = pictureNow(revision, args)
  if (hit) return { picture: Promise.resolve(hit), cancel: () => {}, rank: () => {} }
  const key = keyOf(revision, args)
  let resolve!: Request["resolve"]
  const picture = new Promise<ArrayBuffer | null>((r) => (resolve = r))
  const old = waiting.get(key)
  const r: Request = {
    key,
    args,
    priority: Math.min(priority, old?.priority ?? priority),
    resolve: (b) => {
      old?.resolve(b)
      resolve(b)
    },
  }
  waiting.set(key, r)
  plan()
  return {
    picture,
    rank(priority) {
      if (waiting.get(key) !== r) return
      r.priority = priority
      plan()
    },
    cancel() {
      if (waiting.get(key) === r && !old) {
        waiting.delete(key)
        resolve(null)
      }
    },
  }
}
export function dropRenders(doc: number) {
  for (const [k, b] of cache)
    if (k.startsWith(`${doc}:`)) {
      cache.delete(k)
      cached -= b.byteLength
    }
}
