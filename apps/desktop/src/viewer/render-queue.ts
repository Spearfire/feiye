import { host } from "@/lib/host"

interface Request {
  key: string
  args: { doc: number; page: number; scale: number; turns: number; tile?: [number, number, number, number]; annotations: boolean }
  /** Lower runs first. */
  priority: number
  resolve: (b: ImageBitmap | null) => void
}

/** Two requests in flight keeps the engine busy without building a backlog behind stale zooms. */
const PARALLEL = 2
const CACHE_PIXELS = 90_000_000

const waiting = new Map<string, Request>()
const cache = new Map<string, ImageBitmap>()
let cached = 0
let running = 0

function pump() {
  while (running < PARALLEL && waiting.size) {
    let next: Request | null = null
    for (const r of waiting.values()) if (!next || r.priority < next.priority) next = r
    waiting.delete(next!.key)
    running++
    void run(next!).finally(() => {
      running--
      pump()
    })
  }
}
async function run(r: Request) {
  try {
    const buf = await host.bytes("page.render", r.args)
    const [w, h] = new Uint32Array(buf, 0, 2)
    const bmp = await createImageBitmap(new ImageData(new Uint8ClampedArray(buf, 8), w, h))
    remember(r.key, bmp)
    r.resolve(bmp)
  } catch {
    r.resolve(null)
  }
}
function remember(key: string, bmp: ImageBitmap) {
  cache.set(key, bmp)
  cached += bmp.width * bmp.height
  for (const [k, b] of cache) {
    if (cached <= CACHE_PIXELS || k === key) break
    // Not closed explicitly: a canvas may be about to draw it. Dropping the reference frees it.
    cache.delete(k)
    cached -= b.width * b.height
  }
}

export interface Ticket {
  bitmap: Promise<ImageBitmap | null>
  cancel(): void
}
export function requestRender(revision: number, args: Request["args"], priority: number): Ticket {
  const key = [args.doc, revision, args.page, args.scale.toFixed(4), args.turns, args.tile ?? "", args.annotations].join(":")
  const hit = cache.get(key)
  if (hit) {
    // Refresh recency.
    cache.delete(key)
    cache.set(key, hit)
    return { bitmap: Promise.resolve(hit), cancel: () => {} }
  }
  let resolve!: Request["resolve"]
  const bitmap = new Promise<ImageBitmap | null>((r) => (resolve = r))
  const old = waiting.get(key)
  const r: Request = {
    key,
    args,
    priority,
    resolve: (b) => {
      old?.resolve(b)
      resolve(b)
    },
  }
  waiting.set(key, r)
  pump()
  return {
    bitmap,
    cancel() {
      if (waiting.get(key) === r && !old) {
        waiting.delete(key)
        resolve(null)
      }
    },
  }
}
/** Forget a closed document. */
export function dropRenders(doc: number) {
  for (const [k, b] of cache)
    if (k.startsWith(`${doc}:`)) {
      cache.delete(k)
      cached -= b.width * b.height
    }
}
