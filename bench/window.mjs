// Times what a reader sees: from a click to the frame that shows the finished page.
//
//   node bench/window.mjs <book.pdf> <paper.pdf> <plans.pdf> <scans.pdf>
//
// DEVSERVER and DIST pick the build under test, ROUNDS (3) how often everything is repeated with a
// fresh engine and browser. A page counts as shown once a canvas of exactly the pixels it covers has
// been painted, however the app got it there. Checksums of the painted pages follow the times.
import { spawn } from "node:child_process"
import { mkdtempSync, rmSync } from "node:fs"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { fileURLToPath } from "node:url"

const { chromium } = createRequire(import.meta.url)("playwright")
const root = fileURLToPath(new URL("..", import.meta.url))
const files = process.argv.slice(2).map((f) => resolve(f))
const names = files.map((f) => f.split("/").pop().replace(".pdf", ""))
const exe = process.env.DEVSERVER ?? join(root, "target/release/feiye-devserver")
const dist = process.env.DIST ?? "apps/desktop/dist"
const rounds = Number(process.env.ROUNDS ?? 3)
const port = process.env.PORT ?? "4390"

const times = new Map()
const sums = new Map()
const note = (what, ms) => times.set(what, [...(times.get(what) ?? []), ms])
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

/** Runs in the page before the app: remembers what was painted on which canvas. */
function watch() {
  const drawn = new WeakMap()
  let draws = 0
  const hook = (proto, name) => {
    const old = proto?.[name]
    if (!old) return
    proto[name] = function (...a) {
      const r = old.apply(this, a)
      if (this.canvas instanceof HTMLCanvasElement) drawn.set(this.canvas, { w: this.canvas.width, h: this.canvas.height, n: ++draws })
      return r
    }
  }
  hook(CanvasRenderingContext2D.prototype, "drawImage")
  hook(CanvasRenderingContext2D.prototype, "putImageData")
  hook(self.ImageBitmapRenderingContext?.prototype, "transferFromImageBitmap")
  const canvasOf = (page) => document.querySelector(`main [data-page="${page}"] canvas`)
  /** Some canvas shows every visible part of the page, one of its pixels on each pixel of the screen. */
  const sharp = (page, after = 0) => {
    const paper = document.querySelector(`main [data-page="${page}"]`)
    if (!paper) return false
    const el = document.querySelector("[data-testid=viewer]")
    const out = el.getBoundingClientRect()
    // Without the scroll bars, which keep their room on both sides.
    const left = out.left + (out.width - el.clientWidth) / 2
    const v = { left, top: out.top, right: left + el.clientWidth, bottom: out.top + el.clientHeight }
    const p = paper.getBoundingClientRect()
    const need = [Math.max(p.left, v.left), Math.max(p.top, v.top), Math.min(p.right, v.right), Math.min(p.bottom, v.bottom)]
    return [...paper.querySelectorAll("canvas")].some((c) => {
      const d = drawn.get(c)
      const r = c.getBoundingClientRect()
      if (!d || d.n <= after || d.w !== c.width || d.h !== c.height || !r.width) return false
      return Math.abs(c.width - r.width * devicePixelRatio) < 0.6 && r.left <= need[0] + 1 && r.top <= need[1] + 1 && r.right >= need[2] - 1 && r.bottom >= need[3] - 1
    })
  }
  const visible = () => {
    const box = document.querySelector("[data-testid=viewer]").getBoundingClientRect()
    return [...document.querySelectorAll("main [data-page]")].filter((p) => {
      const r = p.getBoundingClientRect()
      return r.bottom > box.top + 1 && r.top < box.bottom - 1
    }).map((p) => Number(p.dataset.page))
  }
  const until = (ok) => new Promise((done, fail) => {
    const start = performance.now()
    const look = () => (ok() ? done(performance.now()) : performance.now() - start > 30000 ? fail(new Error("not shown")) : requestAnimationFrame(look))
    requestAnimationFrame(look)
  })
  const button = (label) => document.querySelector(`button[aria-label="${label}"]`)
  window.speed = {
    get draws() { return draws },
    sharp, visible, until, button,
    /** Milliseconds from `act` to the frame in which `page` is sharp (and repainted, if asked). */
    async after(act, page, repaint = false) {
      const before = repaint ? draws : 0
      const t = performance.now()
      act()
      return (await until(() => sharp(page(), before))) - t
    },
    page: () => { const s = feiye.get(); return s.tabs.find((t) => t.id === s.active)?.view.page ?? 0 },
    sum(page) {
      const c = canvasOf(page)
      const copy = new OffscreenCanvas(c.width, c.height).getContext("2d")
      copy.drawImage(c, 0, 0)
      let h = 0x811c9dc5
      for (const v of new Uint32Array(copy.getImageData(0, 0, c.width, c.height).data.buffer)) h = Math.imul(h ^ v, 0x01000193) >>> 0
      return h.toString(16).padStart(8, "0")
    },
  }
}

for (let round = 0; round < rounds; round++) {
  const tmp = mkdtempSync(join(tmpdir(), "feiye-window-"))
  const server = spawn(exe, [dist, port], { cwd: root, env: { ...process.env, FEIYE_DATA: join(tmp, "data") }, stdio: "ignore" })
  const browser = await chromium.launch()
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1.5 })
    await page.addInitScript(watch)
    for (let i = 0; ; i++) {
      try { await page.goto(`http://127.0.0.1:${port}`); break } catch (e) { if (i > 40) throw e; await sleep(100) }
    }
    const sum = async (what, p) => { if (!round) sums.set(what, `${sums.get(what) ?? ""} ${await page.evaluate((p) => speed.sum(p), p)}`) }
    for (let i = 0; i < 3; i++) {
      await page.reload({ waitUntil: "commit" })
      note("start until the window is drawn", await page.evaluate(async () => {
        const at = await new Promise((done) => { const look = () => (document.querySelector("h1") ? done(performance.now()) : requestAnimationFrame(look)); look() })
        return at
      }))
      await sleep(200)
    }
    for (const [i, file] of files.entries()) {
      const on = (what) => `${names[i]}: ${what}`
      note(on("open until the first page"), await page.evaluate((f) => speed.after(() => void feiye.open(f), () => {
        const s = feiye.get(); const t = s.tabs.find((t) => t.id === s.active)
        return t?.doc.path === f ? t.view.page : -1
      }), file))
      await sleep(600)
      await sum(on("open"), 0)
      const count = await page.evaluate(() => { const s = feiye.get(); return s.tabs.find((t) => t.id === s.active).geometry.length })
      const some = Math.min(count - 1, 12)
      const turn = (label, k) => page.evaluate(([l, k]) => { const want = speed.page() + k; return speed.after(() => speed.button(l).click(), () => want) }, [label, k])
      for (let p = 1; p <= some; p++) {
        note(on("next page"), await turn("Next page", 1))
        await sleep(150)
        await sum(on("pages"), p)
      }
      for (let p = 1; p <= some; p++) { note(on("back to a page seen before"), await turn("Previous page", -1)); await sleep(60) }
      const zoom = (label) => page.evaluate((l) => {
        const p = speed.page()
        const width = () => document.querySelector(`main [data-page="${p}"]`)?.getBoundingClientRect().width
        const before = width()
        return speed.after(() => speed.button(l).click(), () => (width() === before ? -1 : p))
      }, label)
      for (let k = 0; k < 3; k++) { note(on("zoom in"), await zoom("Zoom in")); await sleep(250) }
      await sum(on("zoomed"), 0)
      for (let k = 0; k < 3; k++) { note(on("zoom back out"), await zoom("Zoom out")); await sleep(250) }

      // A steady drag of the scroll bar, two screens a second: how much of the time is something still missing?
      const roll = await page.evaluate(async () => {
        const el = document.querySelector("[data-testid=viewer]")
        el.scrollTop = 0
        await new Promise((r) => setTimeout(r, 300))
        let missing = 0, frames = 0, worst = 0, last = performance.now()
        const end = last + 3000
        while (last < end && el.scrollTop + el.clientHeight < el.scrollHeight - 2) {
          el.scrollTop += 60
          const now = await new Promise((r) => requestAnimationFrame(r))
          worst = Math.max(worst, performance.now() - last); last = performance.now()
          frames++
          if (!speed.visible().every((p) => speed.sharp(p))) missing++
        }
        return { missing: (100 * missing) / frames, worst }
      })
      note(on("scrolling: frames missing a page, %"), roll.missing)
      note(on("scrolling: slowest frame"), roll.worst)
      await sleep(300)
      note(on("jump to the last page"), await page.evaluate((n) => speed.after(() => speed.button("Last page") ? speed.button("Last page").click() : (document.querySelector("[data-testid=viewer]").scrollTop = 1e9), () => n), count - 1))
      await sleep(300)
      await page.evaluate(() => { document.querySelector("[data-testid=viewer]").scrollTop = 0 })
      await sleep(400)

      const box = await page.locator('main [data-page="0"]').boundingBox()
      await page.evaluate(() => feiye.set({ tool: "highlight" }))
      await sleep(100)
      for (let k = 0; k < 3; k++) {
        const y = box.y + 0.12 * box.width + 30 * k
        await page.mouse.move(box.x + 0.15 * box.width, y); await page.mouse.down(); await page.mouse.move(box.x + 0.6 * box.width, y + 4, { steps: 4 })
        await page.evaluate(() => { const before = speed.draws; addEventListener("pointerup", () => { const t = performance.now(); window.marked = speed.until(() => speed.sharp(0, before)).then((e) => e - t) }, { capture: true, once: true }) })
        await page.mouse.up()
        const ms = await Promise.race([page.evaluate(() => window.marked), sleep(2500).then(() => null)])
        // Pictures have no text to mark.
        if (ms != null) note(on("highlight until it is on the page"), ms)
        await sleep(250)
      }
      await page.evaluate(() => feiye.set({ tool: "select" }))
    }
    for (let k = 0; k < 6; k++) {
      note("switch between two documents", await page.evaluate(() => {
        const s = feiye.get(); const other = s.tabs.find((t) => t.id !== s.active)
        return speed.after(() => feiye.set({ active: other.id }), () => (document.querySelector("[data-testid=viewer]")?.getAttribute("aria-label") === other.doc.name ? other.view.page : -1))
      }))
      await sleep(250)
    }
  } finally {
    await browser.close()
    server.kill()
    rmSync(tmp, { recursive: true, force: true })
  }
}
for (const [what, t] of times) {
  t.sort((a, b) => a - b)
  const at = (q) => t[Math.round((t.length - 1) * q)].toFixed(1).padStart(9)
  console.log(`${what.padEnd(48)}${at(0.5)}${at(0.95)}   n=${t.length}`)
}
for (const [what, s] of sums) console.log(`sum ${what}:${s}`)
