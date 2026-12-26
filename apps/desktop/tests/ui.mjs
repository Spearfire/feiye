// Drives the real interface against the real engine and checks that it works and lines up.
// Build first: `npm run build` here and `cargo build -p feiye-devserver` at the root.
import assert from "node:assert/strict"
import { spawn } from "node:child_process"
import { copyFileSync, mkdtempSync, rmSync } from "node:fs"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

const { chromium } = createRequire(import.meta.url)("playwright")
const root = fileURLToPath(new URL("../../..", import.meta.url))
const tmp = mkdtempSync(join(tmpdir(), "feiye-ui-"))
const shots = process.env.SHOTS
const port = process.env.PORT ?? "4391"
const exe = process.env.DEVSERVER ?? join(root, "target/debug/feiye-devserver")
for (const f of ["report", "form", "rotated"]) copyFileSync(join(root, `tests/fixtures/${f}.pdf`), join(tmp, `${f}.pdf`))
const server = spawn(exe, ["apps/desktop/dist", port], { cwd: root, env: { ...process.env, FEIYE_DATA: join(tmp, "data") }, stdio: "ignore" })
const browser = await chromium.launch()
let failed = 0
const problems = []

const page = await browser.newPage({ viewport: { width: 1440, height: 900 } })
page.setDefaultTimeout(5000)
page.on("pageerror", (e) => problems.push(e.message))
page.on("console", (m) => m.type() === "error" && !m.text().includes("Failed to load resource") && problems.push(m.text().slice(0, 400)))
page.on("response", async (r) => r.status() >= 400 && problems.push(`${r.url().split("/").pop()}: ${await r.text().catch(() => "")}`))

async function test(name, run) {
  problems.length = 0
  try {
    await run()
    assert.deepEqual([...new Set(problems)], [], "errors in the page")
    console.log(`ok    ${name}`)
  } catch (e) {
    failed++
    console.log(`FAIL  ${name}\n      ${e.message.split("\n").slice(0, 12).join("\n      ")}`)
    await page.keyboard.press("Escape")
  }
}
const shot = (name) => shots && page.screenshot({ path: join(shots, `${name}.png`) })
const box = (s) => page.locator(s).first().boundingBox()
const near = (a, b, what) => assert.ok(Math.abs(a - b) <= 0.5, `${what}: ${a} and ${b}`)
const open = async (f) => {
  await page.evaluate((p) => feiye.open(p), join(tmp, f))
  await page.locator("main canvas").first().waitFor()
  await page.waitForTimeout(350)
}
const state = () => page.evaluate(() => { const s = feiye.get(); const t = s.tabs.find((t) => t.id === s.active); return { ...t, dialog: s.dialog?.kind, tool: s.tool } })
const mouse = async (points) => {
  await page.mouse.move(...points[0])
  await page.mouse.down()
  for (const p of points.slice(1)) await page.mouse.move(...p, { steps: 4 })
  await page.mouse.up()
}
const PANELS = ["comment", "sign", "edit", "pages", "form", "redact", "measure", "protect", "export", "compare"]

try {
  for (let i = 0; ; i++) {
    try { await page.goto(`http://127.0.0.1:${port}`); break } catch (e) { if (i > 40) throw e; await new Promise((r) => setTimeout(r, 100)) }
  }
  await page.waitForFunction(() => window.feiye)

  await test("welcome screen is centred", async () => {
    const buttons = await page.locator("main button, [data-welcome] button").evaluateAll((l) => l.map((b) => b.getBoundingClientRect().toJSON()))
    await shot("welcome")
    if (buttons.length) near(Math.min(...buttons.map((b) => b.left)) + Math.max(...buttons.map((b) => b.right)), 1440, "button row centre x2")
  })
  await test("opens a document", async () => {
    await open("report.pdf")
    assert.equal((await state()).doc.page_count, 6)
    await shot("document")
  })
  await test("rails, panels and bars mirror each other", async () => {
    await page.getByRole("button", { name: "Comment and draw", exact: true }).click()
    const [l, r, lp, rp] = await Promise.all(['[data-rail="left"]', '[data-rail="right"]', 'aside[data-panel="left"]', 'aside[data-panel="right"]'].map(box))
    near(l.width, r.width, "rail widths")
    near(lp.width, rp.width, "panel widths")
    near(l.x, 1440 - r.x - r.width, "rail edges")
    near(lp.x, 1440 - rp.x - rp.width, "panel edges")
    near(l.y, r.y, "rail tops")
    near(lp.height, rp.height, "panel heights")
    await shot("panels")
  })
  await test("toolbar is a mirror image around the window centre", async () => {
    const bars = await page.locator('[data-bar="tools"] > div').evaluateAll((l) => l.map((g) => [...g.querySelectorAll("button, [data-slot=separator]")].map((e) => { const b = e.getBoundingClientRect(); return [b.left, b.right, b.top + b.height / 2, b.height] })))
    const [left, , right] = bars
    assert.equal(left.length, right.length, "controls on each side")
    left.forEach((a, i) => {
      const b = right[right.length - 1 - i]
      near(a[0], 1440 - b[1], `control ${i} edge`)
      near(a[3], b[3], `control ${i} height`)
    })
    const c = await box("[data-center]")
    near(c.x + c.width / 2, 720, "centre group")
    near(new Set(bars.flat().map((b) => Math.round(b[2] * 2))).size, 1, "one baseline")
  })
  await test("the zoom shown is the zoom on the page", async () => {
    const label = async () => parseInt(await page.getByLabel("Zoom", { exact: true }).innerText())
    const real = () => page.evaluate(() => { const t = feiye.get().tabs[0]; const p = document.querySelector("[data-page]"); return (p.getBoundingClientRect().width / t.geometry[+p.dataset.page].width / (96 / 72)) * 100 })
    // Growing the window grows a fitted page, and the number has to follow at once, not at the next scroll.
    for (const [width, height] of [[1000, 700], [1900, 1000], [1440, 900]]) {
      await page.setViewportSize({ width, height })
      await page.waitForTimeout(150)
      assert.ok(Math.abs((await label()) - (await real())) < 1, `${await label()}% is shown, ${await real()}% is real`)
    }
  })
  await test("the page and zoom boxes look the same", async () => {
    const look = (name) => page.getByLabel(name, { exact: true }).first().evaluate((e) => { const s = getComputedStyle(e); return [s.borderColor, s.backgroundColor, s.backgroundClip, s.borderRadius, s.width, s.height, s.fontSize, s.fontWeight] })
    await page.mouse.move(720, 500)
    await page.waitForTimeout(250)
    assert.deepEqual(await look("Page"), await look("Zoom"))
  })
  await test("scrolling never changes the zoom", async () => {
    // Its pages are upright and sideways in turn, which used to change a fitted zoom on the way down.
    await open("rotated.pdf")
    await page.evaluate(() => feiye.view({ mode: "continuous", fit: "width" }))
    const seen = new Set()
    for (let i = 0; i < 8; i++) {
      seen.add(await page.getByLabel("Zoom", { exact: true }).innerText())
      await page.locator("[data-testid=viewer]").hover()
      await page.mouse.wheel(0, 700)
      await page.waitForTimeout(120)
    }
    assert.equal(seen.size, 1, [...seen].join(", "))
    await page.evaluate(() => { const s = feiye.get(); feiye.set({ active: s.tabs[0].id, tabs: s.tabs.slice(0, 1) }) })
    await page.waitForTimeout(300)
  })
  await test("zooming out and in by the buttons", async () => {
    const zoom = async () => parseInt(await page.getByLabel("Zoom", { exact: true }).innerText())
    const before = await zoom()
    await page.getByRole("button", { name: "Zoom out", exact: true }).click()
    const less = await zoom()
    assert.ok(less < before, `${before}% became ${less}%`)
    await page.getByRole("button", { name: "Zoom in", exact: true }).click()
    assert.ok((await zoom()) > less)
    await page.evaluate(() => feiye.view({ fit: "width" }))
  })
  await test("rail icons share one grid", async () => {
    const ys = await page.evaluate(() => ["left", "right"].map((s) => [...document.querySelectorAll(`[data-rail=${s}] button`)].map((b) => b.getBoundingClientRect().top)))
    ys[0].forEach((y, i) => near(y, ys[1][i], `row ${i}`))
  })
  await test("zoom, page turning and search", async () => {
    await page.keyboard.press("Control+0")
    await page.keyboard.press("Control+=")
    await page.keyboard.press("End")
    await page.waitForTimeout(200)
    assert.equal((await state()).view.page, 5)
    await page.keyboard.press("Control+f")
    await page.locator("#find").fill("Section 3")
    await page.keyboard.press("Enter")
    await page.waitForFunction(() => feiye.get().tabs[0].search.hits.length > 0)
    await page.waitForTimeout(200)
    assert.equal((await state()).view.page, 2)
    await shot("search")
  })
  for (const p of PANELS) {
    await test(`panel: ${p}`, async () => {
      const i = PANELS.indexOf(p)
      const b = page.locator('[data-rail="right"] button').nth(i)
      if ((await b.getAttribute("aria-pressed")) !== "true") await b.click()
      await page.locator('aside[data-panel="right"]').waitFor()
      await page.waitForTimeout(250)
      const overflow = await page.locator('aside[data-panel="right"]').evaluate((a) => [...a.querySelectorAll("*")].filter((e) => e.getBoundingClientRect().right > a.getBoundingClientRect().right + 0.5).length)
      assert.equal(overflow, 0, "elements stick out of the panel")
      await shot(`panel-${p}`)
    })
  }
  await test("draws, moves back with undo", async () => {
    await page.locator('[data-rail="right"] button').first().click()
    await page.keyboard.press("Home")
    await page.waitForTimeout(200)
    await page.keyboard.press("d")
    const m = await box("main")
    const [x, y] = [m.x + m.width / 2, m.y + m.height / 2]
    await mouse([[x - 80, y], [x - 20, y - 50], [x + 40, y + 30], [x + 90, y - 20]])
    await page.waitForFunction(() => feiye.get().tabs[0].annots?.length === 1)
    await page.keyboard.press("Escape")
    await page.keyboard.press("r")
    await mouse([[x - 100, y + 60], [x + 100, y + 140]])
    await page.waitForFunction(() => feiye.get().tabs[0].annots?.length === 2)
    await page.keyboard.press("Escape")
    await shot("drawing")
    await page.keyboard.press("Control+z")
    await page.waitForFunction(() => feiye.get().tabs[0].annots?.length === 1)
  })
  await test("fills in a form", async () => {
    await open("form.pdf")
    await page.waitForFunction(() => feiye.get().tabs.at(-1).fields?.length > 0)
    const input = page.locator("main input[type=text], main input:not([type]), main textarea").first()
    await input.fill("Ada")
    await input.press("Tab")
    await page.waitForFunction(() => feiye.get().tabs.at(-1).fields.some((f) => f.value === "Ada"))
    await shot("form")
  })
  await test("rotated pages", async () => {
    await open("rotated.pdf")
    await shot("rotated")
  })
  const DIALOGS = ["print", "settings", "shortcuts", "about", "properties", "palette", "goto", "protect", "timestamp", "sanitize", "optimize", "merge", "ocr", "sign-pad", "insert", "extract", "labels", "export",
    "sign", "decor:header_footer", "decor:watermark", "decor:background", "decor:bates"]
  for (const d of DIALOGS) {
    await test(`dialog: ${d}`, async () => {
      const [kind, what] = d.split(":")
      await page.evaluate(([kind, what]) => feiye.dialog({ kind, what }), [kind, what])
      const el = page.getByRole("dialog")
      await el.waitFor()
      await page.waitForTimeout(kind === "print" ? 1500 : 450)
      const b = await el.boundingBox()
      near(b.x + b.width / 2, 720, "centre")
      assert.ok(b.y >= 0 && b.y + b.height <= 900, "fits the window")
      if (kind === "print") {
        const [paper, area] = await Promise.all([box("[data-preview] canvas"), box("[data-preview]")])
        near(paper.x + paper.width / 2, area.x + area.width / 2, "preview centre")
        assert.ok(paper.y > area.y && paper.y + paper.height < area.y + area.height, "the preview stays clear of its controls")
      }
      await shot(`dialog-${d.replace(":", "-")}`)
      await page.keyboard.press("Escape")
      await el.waitFor({ state: "detached" })
    })
  }
  await test("dark theme", async () => {
    await page.evaluate(() => feiye.call("settings.set", { theme: "dark" }))
    await page.reload()
    await page.waitForFunction(() => window.feiye)
    await open("report.pdf")
    assert.ok(await page.evaluate(() => document.documentElement.classList.contains("dark")))
    await shot("dark")
  })
  await test("smallest window", async () => {
    await page.setViewportSize({ width: 940, height: 600 })
    await page.waitForTimeout(300)
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 940)
    await shot("small")
  })
} finally {
  await browser.close()
  server.kill()
  rmSync(tmp, { recursive: true, force: true })
}
console.log(failed ? `\n${failed} failed` : "\nall passed")
process.exit(failed ? 1 : 0)
