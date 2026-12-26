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

export async function start(files, port = process.env.PORT ?? "4397") {
  const tmp = mkdtempSync(join(tmpdir(), "feiye-ui-"))
  for (const f of files) copyFileSync(join(root, `tests/fixtures/${f}.pdf`), join(tmp, `${f}.pdf`))
  const exe = process.env.DEVSERVER ?? join(root, "target/debug/feiye-devserver")
  const server = spawn(exe, ["apps/desktop/dist", port], { cwd: root, env: { ...process.env, FEIYE_DATA: join(tmp, "data") }, stdio: "ignore" })
  const browser = await chromium.launch()
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } })
  page.setDefaultTimeout(5000)
  const problems = []
  page.on("pageerror", (e) => problems.push(e.message))
  page.on("console", (m) => m.type() === "error" && !m.text().includes("Failed to load resource") && problems.push(m.text().slice(0, 400)))
  page.on("response", async (r) => r.status() >= 400 && problems.push(`${r.url().split("/").pop()}: ${await r.text().catch(() => "")}`))
  for (let i = 0; ; i++) {
    try { await page.goto(`http://127.0.0.1:${port}`); break } catch (e) { if (i > 40) throw e; await new Promise((r) => setTimeout(r, 100)) }
  }
  await page.locator("h1").waitFor()

  let failed = 0
  const shot = (name) => process.env.SHOTS && page.screenshot({ path: join(process.env.SHOTS, `${name}.png`) })
  return {
    page, shot, problems,
    at: (f) => join(tmp, f),
    call: (name, args) => page.evaluate(async ([n, a]) => (await fetch(`/cmd/${n}`, { method: "POST", body: JSON.stringify(a) })).json(), [name, args]),
    state: () => page.evaluate(() => { const s = feiye.get(); const t = s.tabs.find((t) => t.id === s.active); return { ...t, active: s.active, split: s.split, tabs: s.tabs.length, dialog: s.dialog?.kind, ask: s.ask?.kind, tool: s.tool, prefs: s.prefs } }),
    async open(f) {
      await page.evaluate((p) => feiye.open(p), join(tmp, f))
      await page.locator("main canvas").first().waitFor()
      await page.waitForTimeout(350)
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
      await page.waitForTimeout(200)
    },
    settled: () => page.waitForTimeout(350),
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
      server.kill()
      rmSync(tmp, { recursive: true, force: true })
      console.log(failed ? `\n${failed} failed` : "\nall passed")
      process.exit(failed ? 1 : 0)
    },
  }
}
