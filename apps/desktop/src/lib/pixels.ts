/**
 * The grid of physical pixels. Windows scales by 125%, 150% and so on, where one CSS pixel is not a
 * whole number of physical ones. Whatever lands between two pixels looks blurred or half a pixel off
 * beside its neighbour, so sizes are multiples of 4 (whole at every 25% step) and the rest comes from here.
 */
import { useLayoutEffect, useRef, useState } from "react"

const ratio = () => devicePixelRatio || 1
/** The nearest whole physical pixel, in CSS pixels. */
export const snap = (v: number, k = ratio()) => Math.round(v * k) / k
/** Downwards, forgiving what fractions lose on the way. */
export const snapDown = (v: number, k = ratio()) => Math.floor(v * k + 0.1) / k
/** A size that leaves two equal margins of whole pixels inside `space`. */
export function snapInside(v: number, space: number, k = ratio()) {
  const [size, room] = [Math.max(1, Math.round(v * k)), Math.round(space * k)]
  const odd = (room - size) % 2 !== 0
  return (odd ? size + (v * k > size ? 1 : -1) || 1 : size) / k
}

function publish() {
  const k = ratio()
  const s = document.documentElement.style
  s.setProperty("--dot", `${1 / k}px`)
  // As wide as a 1px border really is.
  s.setProperty("--hair", `${Math.max(1, Math.floor(k)) / k}px`)
}
const listeners = new Set<() => void>()
/** Moving the window to another monitor changes the ratio, so this keeps watching. */
export function watchPixels() {
  publish()
  matchMedia(`(resolution: ${ratio()}dppx)`).addEventListener("change", () => {
    watchPixels()
    listeners.forEach((f) => f())
  }, { once: true })
}
/** Draws a picture as the engine makes it: width, height, then four bytes for each pixel. */
export function drawPicture(c: HTMLCanvasElement | OffscreenCanvas, picture: ArrayBuffer) {
  const [w, h] = new Uint32Array(picture, 0, 2)
  c.width = w
  c.height = h
  const g = c.getContext("2d") as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D
  g.putImageData(new ImageData(new Uint8ClampedArray(picture, 8), w, h), 0, 0)
}
export function useRatio() {
  const [k, setK] = useState(ratio)
  useLayoutEffect(() => {
    const f = () => setK(ratio())
    listeners.add(f)
    f()
    return () => void listeners.delete(f)
  }, [])
  return k
}
/** Exact size of an element's content, which `clientWidth` rounds. */
export function watchSize(el: Element, f: (width: number, height: number) => void) {
  const ro = new ResizeObserver(([e]) => f(snapDown(e.contentRect.width), snapDown(e.contentRect.height)))
  ro.observe(el)
  return () => ro.disconnect()
}
/** Moves a box between two flexible ones inwards to whole pixels. */
export function useSnapped<T extends HTMLElement>() {
  const ref = useRef<T>(null)
  const k = useRatio()
  useLayoutEffect(() => {
    const el = ref.current!
    const fit = () => {
      const r = el.getBoundingClientRect()
      const [l, right] = [r.left * k, r.right * k]
      el.style.paddingLeft = `${(Math.ceil(l - 0.05) - l) / k}px`
      el.style.paddingRight = `${(right - Math.floor(right + 0.05)) / k}px`
    }
    fit()
    const ro = new ResizeObserver(fit)
    ro.observe(el)
    ro.observe(document.documentElement)
    return () => ro.disconnect()
  }, [k])
  return ref
}
/** Centres a block in the area that scrolls it, on whole pixels, with at least `least` above and below. */
export function useMiddle<T extends HTMLElement>(least: number) {
  const ref = useRef<T>(null)
  const k = useRatio()
  useLayoutEffect(() => {
    const el = ref.current!
    // A margin on its way to its new value would be measured as it was before, and added twice.
    el.style.transitionProperty = "none"
    const place = () => {
      const [r, room] = [el.getBoundingClientRect(), el.parentElement!.getBoundingClientRect()]
      const left = room.left + Math.max(0, snapDown((room.width - r.width) / 2, k))
      el.style.marginLeft = `${snap((parseFloat(el.style.marginLeft) || 0) + left - r.left, k)}px`
      el.style.marginBlock = `${Math.max(least, snapDown((room.height - r.height) / 2, k))}px`
    }
    place()
    const ro = new ResizeObserver(place)
    ro.observe(el)
    ro.observe(el.parentElement!)
    return () => ro.disconnect()
  }, [least, k])
  return ref
}
/** Centres a floating box in the window on whole pixels. `top` fixes its upper edge at that share of the window. */
export function useCentred<T extends HTMLElement>(top?: number) {
  const ref = useRef<T>(null)
  const k = useRatio()
  useLayoutEffect(() => {
    const el = ref.current!
    const place = () => {
      const w = document.documentElement.getBoundingClientRect()
      const s = getComputedStyle(el)
      el.style.left = `${snapDown((w.width - parseFloat(s.width)) / 2, k)}px`
      el.style.top = `${snapDown(top === undefined ? (w.height - parseFloat(s.height)) / 2 : w.height * top, k)}px`
    }
    place()
    const ro = new ResizeObserver(place)
    ro.observe(el)
    ro.observe(document.documentElement)
    return () => ro.disconnect()
  }, [top, k])
  return ref
}
