import { change } from "@/lib/docs"
import { PageTransform } from "@/lib/geometry"
import { call } from "@/lib/host"
import { get, tabById, type Style, type Tab } from "@/lib/store"
import type { Annot, Point, Rect } from "@/lib/types"
import { clamp } from "@/lib/utils"

/** What is printed around a spot on the page: the inside of a box, or a line to write on. */
export interface Place {
  inside: Rect | null
  line: Rect | null
  capitals: number
}
export const TYPED_PADDING = 1
const CLOSE = 5
/** Text this close to a spot, in points, was put there. */
const NEAR = 0.1
/** A box this many times as high as the text has room for more than one line. */
const TALL = 3.5
const LARGEST_BOX = 72

export async function placeAt(tab: Tab, page: number, at: Point, style: Style): Promise<Place | null> {
  if (!get().prefs.snap_fill) return null
  const place = await call<Place>("fill.place", { doc: tab.id, page, at, reach: Math.max(18, style.font_size * 1.5), font: style.font }).catch(() => null)
  const field = tab.fields?.find(({ page: p, rect: r }) => p === page && at[0] >= r[0] && at[0] <= r[2] && at[1] >= r[1] && at[1] <= r[3])
  return place && field ? { ...place, inside: field.rect, line: null } : place
}

/** The page as it is read, in points from its top left corner. */
const upright = (t: PageTransform) => new PageTransform(t.geo, 1, 0)

type Box = ReturnType<PageTransform["box"]>
/** A part of the room above and below the text, or null for standing just above the line. */
const wanted = () => {
  const { fill_down, fill_height } = get().prefs
  return { center: 0.5, line: null, custom: fill_height }[fill_down]
}
/** How far text stands above the bottom of its box, or above its line. */
function lift({ inside, capitals }: Place, box: Box, size: number, height: number | null) {
  const room = box.height - capitals * size
  return !inside || height == null ? size / 5 : room * (room < 0 ? 0.5 : height)
}
const edge = (box: Box, { align, font_size }: Style, padding: number) => {
  const side = font_size / 4 - padding
  return { left: box.left + side, center: box.left + box.width / 2, right: box.left + box.width - side }[align]
}
const over = ({ capitals }: Place, size: number, padding: number) => padding + (capitals + 0.1) * size

/** Where text starts so that it lines up with what is printed: its top, at the side it is aligned to. */
export function textStart(place: Place, t: PageTransform, at: Point, style: Style, padding: number): Point {
  const page = upright(t)
  const [, clicked] = page.toScreen(at)
  const size = style.font_size
  const box = page.box((place.inside ?? place.line)!)
  const x = edge(box, style, padding)
  if (place.inside && box.height > size * TALL) return page.toUser([x, clicked - size / 2])
  return page.toUser([x, box.top + box.height - lift(place, box, size, wanted()) - over(place, size, padding)])
}

/**
 * Where typed text goes when its look changes, so that it keeps its height in the box or its place on the line.
 * With `asked` it goes where new text would go.
 */
async function kept(tab: Tab, a: Annot, patch: Partial<Style>, asked: boolean): Promise<Rect | null> {
  if (a.kind !== "typewriter" || a.rotation || a.contents.includes("\n")) return null
  const old = { font_size: a.font_size, font: a.font, align: a.align ?? "left" } as Style
  const next = { ...old, ...patch }
  const page = upright(new PageTransform(tab.geometry[a.page], 1, 0))
  const text = page.box(a.rect)
  const [x, inward] = { left: [text.left, 1], center: [text.left + text.width / 2, 0], right: [text.left + text.width, -1] }[old.align]
  const near = page.toUser([x + (inward * old.font_size) / 2, text.top + old.font_size / 2])
  const was = await placeAt(tab, a.page, near, old)
  const place = patch.font ? await placeAt(tab, a.page, near, next) : was
  if (!was || !place || !(place.inside ?? place.line)) return null
  const box = page.box((place.inside ?? place.line)!)
  if (place.inside && box.height > next.font_size * TALL) return null
  let height = wanted()
  if (!asked) {
    const above = box.top + box.height - text.top - over(was, old.font_size, TYPED_PADDING)
    const room = box.height - was.capitals * old.font_size
    const at = (h: number | null) => Math.abs(above - lift(was, box, old.font_size, h)) < NEAR
    if (!at(height)) {
      if (at(null)) height = null
      else if (place.line || above < 0 || above > box.height) return null
      else height = room > 0 ? clamp(above / room, 0, 1) : 0.5
    }
  }
  const snapped = asked || Math.abs(x - edge(box, old, TYPED_PADDING)) < NEAR
  const at = edge(box, next, TYPED_PADDING)
  const left = snapped ? at - text.width * { left: 0, center: 0.5, right: 1 }[next.align] : text.left
  const top = box.top + box.height - lift(place, box, next.font_size, height) - over(place, next.font_size, TYPED_PADDING)
  return page.userRect([left, top], [left + text.width, top + text.height])
}

const PLACED: (keyof Style)[] = ["font_size", "font", "align"]
let last: Promise<unknown> = Promise.resolve()
/** Changes the look of what is selected. Typed text stays lined up with what is printed around it. */
export function restyle({ id, selected }: Tab, patch: Partial<Style>, asked = false) {
  // Each change starts where the one before it has put the text.
  return (last = last.catch(() => {}).then(() => apply(id, selected, patch, asked)))
}
async function apply(doc: number, selected: string[], patch: Partial<Style>, asked: boolean) {
  const tab = tabById(doc)
  if (!tab || get().active !== doc) return
  const chosen = tab.annots?.filter((a) => selected.includes(a.id) && !a.locked && a.editable) ?? []
  const rects = asked || PLACED.some((k) => k in patch) ? await Promise.all(chosen.map((a) => kept(tab, a, patch, asked))) : []
  const rest = chosen.filter((_, i) => !rects[i]).map((a) => a.id)
  if (rest.length && Object.keys(patch).length) await change("annot.update", { ids: rest, patch })
  for (const [i, rect] of rects.entries()) {
    if (!rect) continue
    const { id, rect: old } = chosen[i]
    const [dx, dy] = [rect[0] - old[0], rect[1] - old[1]]
    if (Object.keys(patch).length) await change("annot.update", { id, patch: { ...patch, rect } })
    else if (Math.hypot(dx, dy) > 0.01) await change("annot.move", { ids: [id], dx, dy })
  }
}

/** The middle of a printed box, and how much a mark of this size has to shrink to stay clear of its border. */
export function boxCenter(place: Place | null, t: PageTransform, size: number): { center: Point; fit: number } | null {
  if (!place?.inside) return null
  const [x0, y0, x1, y1] = place.inside
  const [short, long] = [Math.min(x1 - x0, y1 - y0), Math.max(x1 - x0, y1 - y0)]
  if (long > LARGEST_BOX || long > short * 3) return null
  return { center: t.toScreen([(x0 + x1) / 2, (y0 + y1) / 2]), fit: Math.min(1, (short * 0.8) / size) }
}

/** A signature in the middle of its box, or standing on its line. */
export function signatureRect(place: Place, t: PageTransform, at: Point, [w, h]: [number, number]): Rect {
  const page = upright(t)
  const box = page.box((place.inside ?? place.line)!)
  if (place.inside) {
    const k = Math.min(1, (box.width - 4) / w, (box.height - 4) / h)
    const [x, y] = [box.left + box.width / 2, box.top + box.height / 2]
    return page.userRect([x - (w * k) / 2, y - (h * k) / 2], [x + (w * k) / 2, y + (h * k) / 2])
  }
  const k = Math.min(1, box.width / w)
  const left = Math.min(Math.max(page.toScreen(at)[0] - (w * k) / 2, box.left), box.left + box.width - w * k)
  return page.userRect([left, box.top - h * k], [left + w * k, box.top])
}

/** A shape drawn nearly over a printed box, or clicked into one, takes the exact shape of the box. */
export function boxShape(place: Place | null, drawn: Rect, clicked: boolean): Rect {
  const inside = place?.inside
  return inside && (clicked || inside.every((v, i) => Math.abs(v - drawn[i]) <= CLOSE)) ? inside : drawn
}
