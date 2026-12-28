import { useLayoutEffect, useRef, useState } from "react"

const ratio = () => devicePixelRatio || 1
export const snap = (v: number, k = ratio()) => Math.round(v * k) / k
export const snapDown = (v: number, k = ratio()) => Math.floor(v * k + 0.1) / k
export function snapInside(v: number, space: number, k = ratio()) {
  const [size, room] = [Math.max(1, Math.round(v * k)), Math.round(space * k)]
  const odd = (room - size) % 2 !== 0
  return (odd ? size + (v * k > size ? 1 : -1) || 1 : size) / k
}

function publish() {
  const k = ratio()
  const s = document.documentElement.style
  s.setProperty("--dot", `${1 / k}px`)
  s.setProperty("--hair", `${Math.max(1, Math.floor(k)) / k}px`)
}
const listeners = new Set<() => void>()
export function watchPixels() {
  publish()
  matchMedia(`(resolution: ${ratio()}dppx)`).addEventListener("change", () => {
    watchPixels()
    listeners.forEach((f) => f())
  }, { once: true })
}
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
export function watchSize(el: Element, f: (width: number, height: number) => void) {
  const ro = new ResizeObserver(([e]) => f(snapDown(e.contentRect.width), snapDown(e.contentRect.height)))
  ro.observe(el)
  return () => ro.disconnect()
}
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
export function useMiddle<T extends HTMLElement>(least: number) {
  const ref = useRef<T>(null)
  const k = useRatio()
  useLayoutEffect(() => {
    const el = ref.current!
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
