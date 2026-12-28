// Starts the interface against a fresh engine, with a folder of sample files.
import assert from "node:assert/strict"
import { spawn } from "node:child_process"
import { copyFileSync, mkdtempSync, rmSync } from "node:fs"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

const { chromium } = createRequire(import.meta.url)("playwright")
const root = fileURLToPath(new URL("../../..", import.meta.url))

/** A fresh engine with a folder of its own. */
export function serve(files, port) {
  const tmp = mkdtempSync(join(tmpdir(), "feiye-ui-"))
  for (const f of files) copyFileSync(join(root, `tests/fixtures/${f}.pdf`), join(tmp, `${f}.pdf`))
  const exe = process.env.DEVSERVER ?? join(root, "target/debug/feiye-devserver")
  const server = spawn(exe, ["apps/desktop/dist", port], { cwd: root, env: { ...process.env, FEIYE_DATA: join(tmp, "data") }, stdio: "ignore" })
  return {
    url: `http://127.0.0.1:${port}`,
    at: (f) => join(tmp, f),
    async stop() {
      server.kill()
      // Windows lets go of its files a moment later.
      rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })
    },
  }
}
/** Newer browsers answer these with a promise, and Windows keeps the one the app runs in up to date. */
const promising = () => {
  for (const name of ["scrollIntoView", "scrollTo", "scrollBy", "scroll"]) {
    const plain = Element.prototype[name]
    Element.prototype[name] = function (...args) { return Promise.resolve(plain.apply(this, args)) }
  }
}
/** Opens the interface, which may be asked for before the engine is up. */
async function visit(page, url) {
  await page.addInitScript(promising)
  for (let i = 0; ; i++) {
    try { return await page.goto(url) } catch (e) { if (i > 40) throw e; await new Promise((r) => setTimeout(r, 100)) }
  }
}

export async function start(files, port = process.env.PORT ?? "4397") {
  const { url, at, stop } = serve(files, port)
  const browser = await chromium.launch()
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } })
  page.setDefaultTimeout(5000)
  const problems = []
  page.on("pageerror", (e) => problems.push(e.message))
  page.on("console", (m) => m.type() === "error" && !m.text().includes("Failed to load resource") && problems.push(m.text().slice(0, 400)))
  page.on("response", async (r) => r.status() >= 400 && problems.push(`${r.url().split("/").pop()}: ${await r.text().catch(() => "")}`))
  await visit(page, url)
  await page.locator("h1").waitFor()

  // The engine may take its time on a busy machine: quiet is when nothing was asked of it for a while.
  const asking = new Set()
  let last = 0
  page.on("request", (r) => r.url().includes("/cmd/") && (asking.add(r), (last = Date.now())))
  for (const over of ["requestfinished", "requestfailed"]) page.on(over, (r) => asking.delete(r) && (last = Date.now()))
  const settled = async () => {
    const start = Date.now()
    // One that is never answered must not hold up everything.
    while (Date.now() - start < 350 || ((asking.size || Date.now() - last < 150) && Date.now() - start < 8000)) await page.waitForTimeout(50)
    await page.evaluate(() => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok))))
  }

  let failed = 0
  const shot = (name) => process.env.SHOTS && page.screenshot({ path: join(process.env.SHOTS, `${name}.png`) })
  return {
    page, shot, problems, browser, url, at,
    call: (name, args) => page.evaluate(async ([n, a]) => (await fetch(`/cmd/${n}`, { method: "POST", body: JSON.stringify(a) })).json(), [name, args]),
    state: () => page.evaluate(() => { const s = feiye.get(); const t = s.tabs.find((t) => t.id === s.active); return { ...t, active: s.active, split: s.split, tabs: s.tabs.length, dialog: s.dialog?.kind, ask: s.ask?.kind, tool: s.tool, prefs: s.prefs } }),
    async open(f) {
      await page.evaluate((p) => feiye.open(p), at(f))
      await page.locator("main canvas").first().waitFor()
      await settled()
    },
    async mouse(points) {
      await page.mouse.move(...points[0])
      await page.mouse.down()
      for (const p of points.slice(1)) await page.mouse.move(...p, { steps: 4 })
      await page.mouse.up()
    },
    async command(words) {
      await page.keyboard.press("Control+k")
      await page.locator("[cmdk-input]").fill(words)
      await page.locator("[cmdk-item]").first().waitFor()
      await page.keyboard.press("Enter")
      await settled()
    },
    settled,
    async test(name, run) {
      if (process.env.ONLY && !name.includes(process.env.ONLY)) return
      problems.length = 0
      try {
        await run()
        assert.deepEqual([...new Set(problems)], [], "errors in the page")
        console.log(`ok    ${name}`)
      } catch (e) {
        failed++
        await shot(`fail-${name.slice(0, 20)}`)
        console.log(`FAIL  ${name}\n      ${e.message.split("\n").slice(0, 12).join("\n      ")}`)
        await page.keyboard.press("Escape")
      }
    },
    async finish() {
      await browser.close()
      await stop()
      console.log(failed ? `\n${failed} failed` : "\nall passed")
      process.exit(failed ? 1 : 0)
    },
  }
}

/**
 * A page at a true Windows display scale. Playwright's own deviceScaleFactor only magnifies the picture:
 * borders are not fitted to physical pixels as they are on a real screen, so measuring it proves nothing.
 */
export async function scaledPage(url, scale) {
  const browser = await chromium.launch({ ignoreDefaultArgs: ["--hide-scrollbars"], args: [`--force-device-scale-factor=${scale}`] })
  const context = await browser.newContext({ viewport: null })
  const page = await context.newPage()
  const cdp = await context.newCDPSession(page)
  const size = async ([width, height]) => {
    await cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false })
    await page.waitForFunction(([w, h]) => Math.abs(innerWidth - w) <= 1 && Math.abs(innerHeight - h) <= 1, [width, height])
  }
  await size([1440, 900])
  page.setDefaultTimeout(15000)
  await visit(page, url)
  await page.locator("h1").waitFor()
  return { page, size, close: () => browser.close() }
}
