import { PageTransform } from "@/lib/geometry"
import { call } from "@/lib/host"
import { get, type Style, type Tab } from "@/lib/store"
import type { Point, Rect } from "@/lib/types"

/** What is printed around a spot on the page: the inside of a box, or a line to write on. */
export interface Place {
  inside: Rect | null
  line: Rect | null
  capitals: number
}
const CLOSE = 5
const LARGEST_BOX = 72

export async function placeAt(tab: Tab, page: number, at: Point, style: Style): Promise<Place | null> {
  if (!get().prefs.snap_fill) return null
  const place = await call<Place>("fill.place", { doc: tab.id, page, at, reach: Math.max(18, style.font_size * 1.5), font: style.font }).catch(() => null)
  const field = tab.fields?.find(({ page: p, rect: r }) => p === page && at[0] >= r[0] && at[0] <= r[2] && at[1] >= r[1] && at[1] <= r[3])
  return place && field ? { ...place, inside: field.rect, line: null } : place
}

/** The page as it is read, in points from its top left corner. */
const upright = (t: PageTransform) => new PageTransform(t.geo, 1, 0)

/** Where text starts so that it lines up with what is printed: its top, at the side it is aligned to. */
export function textStart(place: Place, t: PageTransform, at: Point, style: Style, padding: number): Point {
  const page = upright(t)
  const [, clicked] = page.toScreen(at)
  const size = style.font_size
  const box = page.box((place.inside ?? place.line)!)
  const side = size / 4 - padding
  const x = { left: box.left + side, center: box.left + box.width / 2, right: box.left + box.width - side }[style.align]
  const over = padding + (place.capitals + 0.1) * size
  if (place.inside && box.height > size * 3.5) return page.toUser([x, clicked - size / 2])
  const middle = place.inside && get().prefs.fill_down === "center"
  return page.toUser([x, (middle ? box.top + (box.height + place.capitals * size) / 2 : box.top + box.height - size / 5) - over])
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
