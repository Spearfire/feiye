// Measures the interface: every control on whole physical pixels, every icon in the middle of its
// button, every bar on one line, everything central on the centre line, at many window sizes and
// Windows display scales. `VERBOSE=1` lists each finding.
import assert from "node:assert/strict"
import { availableParallelism } from "node:os"
import { scaledPage, serve, start } from "./harness.mjs"

const only = process.env.SCALES?.split(",").map(Number)
const SCALES = only ?? [1, 1.25, 1.5, 1.75, 2]
/** The screens people have, in physical pixels. A maximized window is as large as one of them, divided by the scale. */
const SCREENS = [[1366, 768], [1600, 900], [1920, 1080], [1920, 1200], [2560, 1440], [3440, 1440], [3840, 2160]]
/** In CSS pixels: the smallest window, and two with odd sides. */
const WINDOWS = [[940, 600], [1093, 615], [1441, 901]]
const sizesAt = (scale) => {
  const all = [...WINDOWS, ...SCREENS.map((s) => s.map((v) => Math.round(v / scale))).filter(([w, h]) => w >= 940 && h >= 600)]
  return [...new Map(all.map((s) => [`${s}`, s])).values()]
}

/** Runs in the page. Everything is compared in physical pixels. */
function measure() {
  const k = devicePixelRatio
  const found = []
  const name = (e) => e.getAttribute("aria-label") || e.dataset.slot || e.dataset.bar || e.textContent?.trim().slice(0, 24) || e.tagName
  const where = (e) => e.closest("[data-bar],[data-rail],[data-panel],[role=dialog],main")?.getAttribute("data-bar") ?? e.closest("[data-rail]")?.dataset.rail?.concat(" rail") ?? e.closest("[data-panel]")?.dataset.panel?.concat(" panel") ?? (e.closest("[role=dialog]") ? "dialog" : "main")
  const r = (e, s) => +(e.getBoundingClientRect()[s] * k).toFixed(2)
  const say = (rule, e, off) => found.push({ rule, what: `${where(e)} › ${name(e)}`, off: +off.toFixed(3), at: [r(e, "left"), r(e, "right"), r(e, "top"), r(e, "bottom")] })
  const rect = (e) => { const r = e.getBoundingClientRect(); return { l: r.left * k, r: r.right * k, t: r.top * k, b: r.bottom * k, w: r.width * k, h: r.height * k, cx: (r.left + r.right) / 2 * k, cy: (r.top + r.bottom) / 2 * k } }
  const seen = (e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth && e.checkVisibility({ opacityProperty: false, visibilityProperty: true }) && !e.closest("[data-page], [data-sonner-toaster], .sr-only, [data-loose]") }
  const all = (q, from = document) => [...from.querySelectorAll(q)].filter(seen)
  const frac = (v) => Math.abs(v - Math.round(v))
  const EPS = 0.04
  // An open dialog hides the window behind it.
  const root = document.querySelector("[role=dialog]") ?? document
  const scrolled = (e) => { for (let p = e.parentElement; p; p = p.parentElement) if (p.scrollTop % 1 || p.scrollLeft % 1) return true; return false }

  // 1. On the grid of physical pixels.
  for (const e of all("button, input:not([type=hidden], [aria-hidden]), textarea, [role=combobox], [data-slot=separator], [data-slot=item], [data-slot=progress], [data-bar], [data-rail], [data-panel=left], [data-panel=right], header, footer", root)) {
    if (scrolled(e)) continue
    const r = rect(e)
    const off = Math.max(frac(r.l), frac(r.r), frac(r.t), frac(r.b))
    if (off > EPS) say("grid", e, off)
  }
  // A filled button is painted as large as an outlined one: up to its edge, not to the inside of a border nobody sees.
  for (const b of all("button:is([data-variant=default], [data-variant=secondary], [data-variant=destructive])", root)) {
    const s = getComputedStyle(b)
    if (s.backgroundClip !== "border-box") say("painted", b, parseFloat(s.borderTopWidth) * k)
  }
  // 2. A lone icon sits in the middle of its button.
  for (const b of all("button", root)) {
    const icons = [...b.querySelectorAll("svg")].filter(seen)
    if (icons.length !== 1 || b.textContent.trim()) continue
    const [i, r] = [rect(icons[0]), rect(b)]
    const off = Math.max(Math.abs(i.cx - r.cx), Math.abs(i.cy - r.cy))
    if (off > EPS) say("icon", b, off)
  }
  // 3. One line and one height per bar.
  for (const bar of all("[data-bar], [data-panel] > header, section[aria-label] > header, [data-header]", root)) {
    const r = rect(bar), s = getComputedStyle(bar)
    const mid = (r.t + parseFloat(s.borderTopWidth) * k + r.b - parseFloat(s.borderBottomWidth) * k) / 2
    // In a narrow window some have a second row on purpose. Then each row has a line of its own.
    const grid = bar.querySelector(".centre-line"), rows = grid ? getComputedStyle(grid).gridTemplateRows.split(" ").length : 1
    const kids = all("button, input, [data-slot=separator], h2, [data-line]", bar)
    for (const e of kids) {
      const line = rows > 1 ? rect(kids.find((o) => rect(o).t < rect(e).cy && rect(o).b > rect(e).cy)).cy : mid
      const off = Math.abs(rect(e).cy - line)
      if (off > EPS) say("line", e, off)
    }
  }
  // 4. On the centre line of whatever they belong to.
  const centre = (e, of, rule = "centre") => { if (e && of) { const off = Math.abs(rect(e).cx - rect(of).cx); if (off > (Math.round(rect(e).w) % 2 === Math.round(rect(of).w) % 2 ? EPS : 0.5 + EPS)) say(rule, e, off) } }
  if (root === document) {
    for (const e of all("[data-center]")) centre(e, e.closest("[data-center-of]") ?? document.getElementById("root"))
    // 5. Rails, bars and their controls mirror each other.
    const W = rect(document.getElementById("root"))
    const [a, b] = ["left", "right"].map((s) => all(`[data-rail=${s}] button`))
    a.forEach((e, i) => { const o = rect(b[i]), m = rect(e); const off = Math.max(Math.abs(m.t - o.t), Math.abs(m.l - W.l - (W.r - o.r))); if (off > EPS) say("mirror", e, off) })
    const [pl, pr] = ["left", "right"].map((s) => all(`[data-panel=${s}]`)[0])
    if (pl && pr) { const off = Math.abs(rect(pl).l - W.l - (W.r - rect(pr).r)) + Math.abs(rect(pl).w - rect(pr).w); if (off > EPS) say("mirror", pl, off) }
    for (const box of all("[data-mirror]")) {
      const r = rect(box), kids = all("button, input, [data-slot=separator], [data-side]", box).map(rect)
      kids.forEach((m, i) => { const o = kids[kids.length - 1 - i]; const off = Math.max(Math.abs(m.l - r.l - (r.r - o.r)), Math.abs(m.w - o.w)); if (off > EPS) say("mirror", box, off) })
    }
    // 6. Nothing in a bar touches or covers its neighbour, or is cut off.
    for (const bar of all("[data-bar=title], [data-bar=tools]")) {
      const kids = all("button, input", bar).filter((e) => !e.closest("button button")).map((e) => [e, rect(e)]).sort((x, y) => x[1].l - y[1].l)
      kids.forEach(([e, m], i) => { const o = kids[i + 1]; if (o && m.r > o[1].l + EPS) say("overlap", e, m.r - o[1].l); if (m.r > W.r + EPS || m.l < W.l - EPS) say("cut off", e, 1) })
    }
    // Page pictures are central in their cell or panel.
    for (const e of all("[data-thumb]")) {
      const cell = e.closest("[role=option], [data-side], button")
      const off = Math.abs(rect(e).cx - rect(cell).cx)
      if (off > EPS || frac(rect(e).l) > EPS) say("picture", cell, off)
    }
    // 7. The paper is central in its viewer.
    for (const v of all("[data-testid=viewer]")) {
      const r = rect(v), pages = [...v.querySelectorAll("[data-page]")].map(rect)
      const rows = Map.groupBy(pages, (p) => Math.round(p.t + p.h / 2))
      for (const row of rows.values()) {
        const [l, rr] = [Math.min(...row.map((p) => p.l)), Math.max(...row.map((p) => p.r))]
        if (v.scrollWidth > v.clientWidth || v.dataset.mode === "cover") continue
        const off = Math.abs((l + rr) / 2 - r.cx)
        if (off > EPS) found.push({ rule: "paper", what: "viewer", off, at: [l, rr, r.l, r.r, v.clientWidth * k, v.offsetWidth * k, parseFloat(getComputedStyle(v).width) * k] })
        row.forEach((p) => { const f = Math.max(frac(p.l), frac(p.r)); if (f > EPS) say("paper grid", v, f) })
      }
    }
  } else {
    // `innerWidth` is rounded; the page itself is not.
    const w = rect(document.documentElement)
    const r = rect(root), off = Math.max(Math.abs(r.cx - w.cx), root.querySelector("[cmdk-root]") ? 0 : Math.abs(r.cy - w.cy))
    if (off > 0.5 + EPS) say("centre", root, off)
    const edges = Math.max(frac(r.l), frac(r.r), frac(r.t), frac(r.b))
    if (edges > EPS) say("grid", root, edges)
    // Its title and its close button are on one line.
    const [title, x] = [root.querySelector("[data-slot=dialog-title]"), root.querySelector("[data-slot=dialog-close]")]
    if (title && x && Math.abs(rect(title).cy - rect(x).cy) > EPS) say("line", x, Math.abs(rect(title).cy - rect(x).cy))
    // All of it is in the window, under the title bar, and nothing in it is wider than it is.
    const top = rect(document.querySelector("[data-bar=title]")).b
    const out = Math.max(top - r.t, r.b - w.b, -r.l, r.r - w.r)
    if (out > EPS) say("cut off", root, out)
    for (const e of all("[data-slot=scroll-area-viewport]", root)) if (e.scrollWidth > e.clientWidth) say("cut off", e, e.scrollWidth - e.clientWidth)
    // The buttons that answer it are of one size.
    const answers = all("[data-slot=dialog-footer] > div:last-child > button", root).map(rect)
    for (const b of answers) if (Math.abs(b.w - answers[0].w) > EPS || Math.abs(b.h - answers[0].h) > EPS) say("mirror", root, Math.abs(b.w - answers[0].w))
  }
  // A message is central, on the grid and in the window, its picture beside the middle of its words.
  const message = document.querySelector("[data-sonner-toast][data-front=true][data-mounted=true]")
  if (message) {
    const r = rect(message), off = Math.max(frac(r.l), frac(r.r), frac(r.t), frac(r.b))
    if (off > EPS) say("grid", message, off)
    centre(message, document.documentElement)
    if (r.b > innerHeight * k || r.l < 0 || r.t < 0) say("cut off", message, 1)
    const [icon, words] = [message.querySelector("[data-icon] svg"), message.querySelector("[data-content]")]
    if (icon && words && Math.abs(rect(icon).cy - rect(words).cy) > 0.5 + EPS) say("line", message, Math.abs(rect(icon).cy - rect(words).cy))
  }
  // 8. Words centred in a control are central, whatever stands beside them.
  for (const e of all("[data-centred]", root)) {
    const t = document.createRange(); t.selectNodeContents(e)
    const b = t.getBoundingClientRect(), r = rect(e.closest("button, [data-field]") ?? e)
    const off = Math.abs((b.left + b.right) / 2 * k - r.cx)
    if (off > 0.3) say("words", e, off)
  }
  return found
}

const t = await start(["report"])
let total = 0
const tally = new Map()
const inks = []
const caught = []
/** Measures once the window has been drawn anew and nothing is growing into place any more. All in one go, as there are thousands. */
const still = `(async () => {
  const frame = () => new Promise(requestAnimationFrame)
  await frame()
  do await frame()
  while (document.getAnimations().some((a) => a.playState === "running" && a.effect.getTiming().iterations !== Infinity))
  return (${measure})()
})()`
const look = async (page, state) => {
  let now = await page.evaluate(still)
  if (now.length) {
    // On a busy machine the window may still be settling. Whatever is really wrong is still wrong a moment later.
    await page.waitForTimeout(500)
    now = await page.evaluate(still)
  }
  for (const f of now) {
    total++
    const key = `${f.rule.padEnd(10)} ${f.what}`
    const old = tally.get(key) ?? { n: 0, worst: 0, seen: new Set() }
    old.n++; old.worst = Math.max(old.worst, f.off); old.seen.add(state)
    if (process.env.TRACE && key.includes(process.env.TRACE)) console.log(state, JSON.stringify(f))
    tally.set(key, old)
  }
}
/** Shown instead of those on this machine, which may have any number. */
const CERTIFICATES = [false, true].map((expired) => ({ id: `${expired}`, name: "Ada Example", issuer: "Example", email: null, expires: "2030-01-01T00:00:00Z", source: "file", expired }))
const DIALOGS = [
  ...["settings", "about", "goto", "properties", "protect", "export", "merge", "batch", "access", "optimize", "insert", "extract", "crop", "print", "shortcuts", "zoom",
    "palette", "sanitize", "timestamp", "ocr", "resize", "replace", "labels", "sign", "sign-pad"].map((kind) => ({ kind })),
  { kind: "batch", bates: true }, { kind: "export", protect: true }, { kind: "export", format: "png" }, { kind: "extract", split: true }, { kind: "sign", certificates: CERTIFICATES }, { kind: "sign", certify: true, certificates: CERTIFICATES }, { kind: "calibrate", length: 100 },
  ...["header_footer", "watermark", "background", "bates"].map((what) => ({ kind: "decor", what })), { kind: "link", page: 0, rect: [10, 10, 90, 30] },
  { kind: "update", update: { version: "9.9.9", notes: "Fixes.\n".repeat(30) } },
]
/** Questions the app asks by itself. */
const ASKS = [
  { kind: "password", path: "report.pdf", wrong: true }, { kind: "unsaved", names: ["report.pdf", "form.pdf"] }, { kind: "unsaved", names: ["report.pdf"] },
  { kind: "confirm", title: "Flatten the Form?", body: "Fields become plain page content.", action: "Flatten" }, { kind: "recover", names: ["report.pdf"] }, { kind: "redactions", name: "report.pdf", count: 2 },
]
const RIGHT = ["comment", "sign", "edit", "form", "redact", "measure", "protect", "export", "pages", "compare"]
const LEFT = ["pages", "outline", "search", "comments", "attachments", "layers", "signatures"]
// Each part at each scale is a browser and an engine of its own, as many at once as the machine can carry.
const PARTS = { window: measureWindow, panels: measurePanels, questions: measureQuestions, dialogs: (o) => measureDialogs(o, 0), others: (o) => measureDialogs(o, 1) }
const queue = SCALES.flatMap((scale) => Object.values(PARTS).map((part) => [scale, part])).map((job, i) => [...job, Number(process.env.PORT ?? 4397) + 1 + i])
await Promise.all(Array.from({ length: Math.max(1, Math.min(queue.length, availableParallelism() >> 1)) }, async () => {
  while (queue.length) await measureAt(...queue.shift())
}))
async function measureAt(scale, part, port) {
  const { url, at, stop } = serve(["report", "form"], port)
  const { page, size, close } = await scaledPage(url, scale)
  const sizes = sizesAt(scale)
  const everySize = async (state) => { for (const s of sizes) { await size(s); await look(page, `${state} ${s} @${scale}`) } await size([1440, 900]) }
  const set = (s) => page.evaluate((s) => feiye.set(s), s)
  const prefs = (p) => page.evaluate((p) => feiye.set((s) => ({ prefs: { ...s.prefs, ...p } })), p)
  const view = (v) => page.evaluate((v) => feiye.view(v), v)
  // Also with the animations of Windows turned off.
  if (part === measureWindow) for (const reducedMotion of ["reduce", "no-preference"]) {
    await page.emulateMedia({ reducedMotion })
    // As it opens. Any change of size would put it right.
    await page.reload()
    await page.locator("h1").first().waitFor()
    await look(page, `welcome ${reducedMotion} at first @${scale}`)
    for (const s of sizes) { await size(s); await look(page, `welcome ${reducedMotion} ${s} @${scale}`) }
  }
  // Blurring a whole 4K window takes a second without a graphics card, and moves nothing.
  await page.addStyleTag({ content: "* { backdrop-filter: none !important }" })
  await size([1440, 900])
  await page.evaluate((f) => feiye.open(f), at("form.pdf"))
  await page.evaluate((f) => feiye.open(f), at("report.pdf"))
  await page.locator("main canvas").first().waitFor()
  await page.waitForTimeout(400)
  await part({ page, scale, sizes, size, everySize, set, prefs, view })
  await close()
  await stop()
}
async function measureWindow({ page, scale, sizes, size, set, prefs, view }) {
  const doc = await page.evaluate(() => feiye.get().active)
  await set({ active: null })
  for (const s of sizes) { await size(s); await look(page, `recent files ${s} @${scale}`) }
  await set({ active: doc })
  await page.locator("main canvas").first().waitFor()
  for (const s of sizes) {
    await size(s)
    for (const [left, right] of [[null, null], ["pages", null], ["pages", "comment"]]) {
      await prefs({ left, right })
      for (const fit of ["width", "page"]) { await view({ fit }); await look(page, `${left}/${right} ${fit} ${s} @${scale}`) }
    }
  }
  await size([1440, 900])
  for (const mode of ["single", "continuous", "double", "double-continuous"]) for (const zoom of [0.5, 0.67, 1.1]) {
    await view({ mode, zoom, fit: "none" })
    await look(page, `${mode} ${zoom} @${scale}`)
  }
  await view({ mode: "continuous", fit: "width" })
  // Two versions side by side.
  await prefs({ left: null, right: "compare" })
  for (const s of [[1440, 900], [1093, 615]]) { await size(s); await look(page, `choosing what to compare ${s} @${scale}`) }
  await size([1440, 900])
  await page.locator("[data-panel=right]").getByRole("button", { name: "form.pdf" }).click()
  await page.locator("main [data-side]").first().waitFor()
  for (const s of [[1440, 900], [1367, 768], [1093, 615]]) { await size(s); await look(page, `compare ${s} @${scale}`) }
  await prefs({ right: "pages" })
  for (const s of [[1440, 900], [1367, 768], [1093, 615]]) { await size(s); await look(page, `organize ${s} @${scale}`) }
  await prefs({ left: null, right: null })
  for (const s of [[1440, 900], [1367, 768]]) {
    await size(s)
    await page.keyboard.press("Control+\\")
    await page.waitForTimeout(250)
    await look(page, `split ${s} @${scale}`)
    await set({ split: null })
  }
  // One more button in the title bar.
  await prefs({ lockdown: true })
  for (const s of sizes) { await size(s); await look(page, `lockdown ${s} @${scale}`) }
  await prefs({ lockdown: false })
  // The notice with the most in it.
  await page.evaluate(() => {
    feiye.host.checkUpdate = async () => ({ version: "9.9.9", notes: "", download: async () => {}, install: async () => {} })
    return feiye.checkForUpdate(false)
  })
  await page.getByLabel("Don't Show Again").waitFor()
  await page.waitForTimeout(450)
  for (const s of sizes) { await size(s); await look(page, `update ${s} @${scale}`) }
  await page.getByRole("button", { name: "Later" }).click()
  await page.locator("[data-sonner-toast]").waitFor({ state: "detached" })
  await page.evaluate(() => void (feiye.host.checkUpdate = async () => null))
  // A short message and one with a picture for trouble.
  for (const s of sizes) {
    await size(s)
    for (const say of [() => feiye.checkForUpdate(true), () => feiye.open("missing.pdf")]) {
      await page.evaluate(say)
      await page.locator("[data-sonner-toast][data-front=true][data-mounted=true]").waitFor()
      await page.waitForTimeout(450) // It slides in.
      await look(page, `message ${s} @${scale}`)
    }
  }
  await size([1440, 900])
  // The numbers in the middle of the toolbar: their ink, not just their boxes.
  await page.mouse.move(5, 5)
  for (const n of [0, 1, 3, 5]) for (const zoom of [0.71, 1, 1.45]) {
    await view({ page: n, zoom, fit: "none" })
    await page.waitForTimeout(200)
    for (const name of ["Page", "Zoom"]) inks.push({ k: scale, what: `${name} ${n + 1} ${zoom} @${scale}`, ...(await ink(page, name, scale)) })
  }
  // The measuring itself has to notice half a pixel.
  await page.addStyleTag({ content: "[data-rail=left] button:first-child { position: relative; top: 0.5px }" })
  caught.push((await page.evaluate(measure)).some((f) => f.what === "left rail › Page Thumbnails"))
}
async function measurePanels({ page, everySize, prefs, view }) {
  await view({ mode: "continuous", fit: "width" })
  for (const left of LEFT) { await prefs({ left, right: "comment" }); await page.waitForTimeout(150); await everySize(`left ${left}`) }
  for (const right of RIGHT) { await prefs({ left: "pages", right }); await page.waitForTimeout(150); await everySize(`right ${right}`) }
}
async function measureQuestions({ page, everySize, set }) {
  for (const ask of ASKS) {
    await page.evaluate((ask) => feiye.set({ ask: { ...ask, resolve: () => {} } }), ask)
    await page.getByRole("dialog").waitFor()
    await page.waitForTimeout(150)
    await everySize(`question ${ask.kind}`)
    await set({ ask: null })
    await page.getByRole("dialog").waitFor({ state: "detached" })
  }
}
async function measureDialogs({ page, everySize, set }, half) {
  let certificates = []
  await page.route("**/cmd/sign.identities", (r) => r.fulfill({ json: certificates }))
  for (const d of DIALOGS.filter((_, i) => i % 2 === half)) {
    const { certificates: own = [], ...plain } = d
    certificates = own
    const { kind } = d
    await page.evaluate((d) => feiye.dialog(d), plain)
    await page.getByRole("dialog").waitFor()
    await page.waitForTimeout(200)
    // The printer says what it can do.
    if (kind === "print") await page.getByRole("combobox", { name: "Paper" }).filter({ hasText: /\S/ }).waitFor()
    await everySize(`dialog ${kind}`)
    if (kind === "settings") for (const part of ["Appearance", "Features", "Privacy and Updates"]) {
      await page.getByRole("tab", { name: part }).click()
      await everySize(`settings ${part}`)
    }
    await set({ dialog: null })
    await page.getByRole("dialog").waitFor({ state: "detached" })
  }
}
/** Where the ink of a control's text lies, from the picture itself. */
async function ink(page, name, k) {
  const el = page.getByLabel(name, { exact: true }).first()
  const png = (await el.screenshot({ scale: "device" })).toString("base64")
  return page.evaluate(async ([png, k]) => {
    const img = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob())
    const c = new OffscreenCanvas(img.width, img.height).getContext("2d")
    c.drawImage(img, 0, 0)
    const { data, width: w, height: h } = c.getImageData(0, 0, img.width, img.height)
    const at = (x, y) => data[(y * w + x) * 4]
    const base = at(Math.round(6 * k), h >> 1)
    let [l, r, t, b] = [w, 0, h, 0]
    const edge = Math.ceil(5 * k)
    for (let y = edge; y < h - edge; y++) for (let x = edge; x < w - edge; x++)
      if (Math.abs(at(x, y) - base) > 60) [l, r, t, b] = [Math.min(l, x), Math.max(r, x + 1), Math.min(t, y), Math.max(b, y + 1)]
    // The first character alone: both boxes start with a digit, and digits share their top and foot.
    let [top, foot, on] = [h, 0, false]
    for (let x = l; x < r; x++) {
      const column = []
      for (let y = edge; y < h - edge; y++) if (Math.abs(at(x, y) - base) > 60) column.push(y)
      if (!column.length) break
      top = Math.min(top, column[0])
      foot = Math.max(foot, column.at(-1) + 1)
    }
    return { top, foot, x: (l + r - w) / 2 }
  }, [png, k])
}
const list = [...tally].sort((a, b) => b[1].n - a[1].n)
const byRule = {}
for (const [k, v] of list) byRule[k.slice(0, 10).trim()] = (byRule[k.slice(0, 10).trim()] ?? 0) + v.n
console.log(total ? `${total} findings: ${JSON.stringify(byRule)}` : "everything measured is on the grid, in line and centred")
for (const [k, v] of list.slice(0, process.env.VERBOSE ? 400 : 40)) console.log(`${String(v.n).padStart(5)}  ${k}  worst ${v.worst} px  e.g. ${[...v.seen][0]}`)
await t.test("measured", async () => assert.equal(total, 0))
await t.test("numbers are in the middle of their boxes", async () => {
  if (process.env.VERBOSE) for (const i of inks) console.log(i.what.padEnd(22), i.x)
  // Digits are not symmetrical themselves: "1" stands to the right in its space. One CSS pixel is allowed for that.
  const off = inks.filter((i) => Math.abs(i.x) / i.k > 1)
  assert.deepEqual(off, [])
})
await t.test("page and zoom are on one baseline", async () => {
  const digit = (what) => inks.filter((i) => i.what.startsWith(what) && i.what.includes(" 1 1 @")).map((i) => [i.what.split("@")[1], i.top, i.foot])
  assert.deepEqual(digit("Page"), digit("Zoom"))
})
await t.test("half a pixel is noticed", async () => assert.ok(caught.length && caught.every(Boolean)))
await t.finish()
