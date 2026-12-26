/**
 * Pictures arrive packed without loss: `width, height`, then blocks that begin with `count << 2 | kind`.
 * The other half is `shelf.rs` in feiye-render.
 */
const RUN = 1
const GRAY = 2
const grays = Uint32Array.from({ length: 256 }, (_, g) => ((255 << 24) | (g << 16) | (g << 8) | g) >>> 0)

/** Kept between pictures: asking for fresh memory costs more than filling it. */
let room = new Uint32Array(0)

/** Puts a picture on a canvas of its own size. */
export function paint(packed: ArrayBuffer, canvas: HTMLCanvasElement) {
  const words = new Uint32Array(packed)
  const bytes = new Uint8Array(packed)
  const [w, h] = words
  const total = w * h
  // Room for an unusually large picture is given back with the next one.
  if (room.length < total || room.length > total * 4) room = new Uint32Array(total)
  const out = room
  let to = 0
  for (let at = 2; at < words.length; ) {
    const n = words[at] >>> 2
    const kind = words[at++] & 3
    if (kind === RUN) {
      const c = words[at++]
      if (n < 24) for (let i = to; i < to + n; i++) out[i] = c
      else out.fill(c, to, to + n)
    } else if (kind === GRAY) {
      const from = at * 4
      for (let i = 0; i < n; i++) out[to + i] = grays[bytes[from + i]]
      at += (n + 3) >> 2
    } else {
      if (n < 24) for (let i = 0; i < n; i++) out[to + i] = words[at + i]
      else out.set(words.subarray(at, at + n), to)
      at += n
    }
    to += n
  }
  if (canvas.width !== w) canvas.width = w
  if (canvas.height !== h) canvas.height = h
  canvas.getContext("2d", { alpha: false })!.putImageData(new ImageData(new Uint8ClampedArray(out.buffer as ArrayBuffer, 0, total * 4), w, h), 0, 0)
}
