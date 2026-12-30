import assert from "node:assert/strict"
import { copyFileSync, mkdirSync, readdirSync, readFileSync } from "node:fs"
import { start } from "./harness.mjs"

const t = await start(["report", "form", "rotated", "damaged"])
const { page, test, open, state, command, settled, mouse, shot, at } = t
const DPI = Number(process.env.EXPORT_DPI ?? 400)
const first = () => page.locator('main [data-page="0"]').first().boundingBox()
const prefs = (p) => page.evaluate((p) => app.set({ tool: "select", prefs: { ...app.get().prefs, ...p } }), p)
const titled = (name) => page.getByRole("dialog", { name })
const dirty = async () => (await state()).doc.dirty
async function box(x = 60, y = 60, w = 120, h = 80) {
  const p = await first()
  await mouse([[p.x + x, p.y + y], [p.x + x + w, p.y + y + h]])
  await settled()
}
async function menu(x, y, item) {
  await page.mouse.click(x, y, { button: "right" })
  await page.getByRole("menuitem", { name: item, exact: true }).click()
  await page.waitForTimeout(500)
}

try {
  await open("report.pdf")
  await test("undoing everything leaves nothing to save", async () => {
    await page.keyboard.press("r")
    await box()
    await page.waitForFunction(() => app.get().tabs[0].doc.dirty)
    await page.keyboard.press("Control+z")
    await settled()
    assert.equal(await dirty(), false)
    await page.keyboard.press("Control+y")
    await settled()
    assert.equal(await dirty(), true)
    await command("Revert")
    await titled(/^Revert/).getByRole("button", { name: "Revert" }).click()
    await settled()
    assert.equal(await dirty(), false)
  })
  await test("another tool's key in the middle of a drag", async () => {
    const p = await first()
    for (const [a, b] of ["ro", "rl", "lr", "rt"]) {
      await page.keyboard.press(a)
      await page.mouse.move(p.x + 80, p.y + 80)
      await page.mouse.down()
      await page.mouse.move(p.x + 120, p.y + 120)
      await page.keyboard.press(b)
      await page.mouse.move(p.x + 200, p.y + 160, { steps: 5 })
      await page.mouse.up()
      await settled()
      assert.equal(await page.getByText("could not be shown").count(), 0)
      assert.equal((await state()).annots.length, 0, "the drag is dropped")
      await page.keyboard.press("Escape")
      await page.keyboard.press("Escape")
    }
  })
  await test("right-click, Type Here, then typing", async () => {
    await prefs({ right: null })
    const p = await first()
    await menu(p.x + 300, p.y + 60, "Type Here")
    await page.keyboard.type("hello sir", { delay: 20 })
    await page.keyboard.press("Control+Enter")
    await page.mouse.click(p.x + 500, p.y + 30)
    await settled()
    const made = (await state()).annots.find((a) => a.kind === "typewriter")
    assert.equal(made?.contents, "hello sir")
    await page.keyboard.press("Escape")
  })
  await test("right-click, Add a Note Here, then typing", async () => {
    const p = await first()
    await menu(p.x + 400, p.y + 90, "Add a Note Here")
    await page.waitForFunction(() => document.activeElement?.matches("textarea[data-interactive]"))
    await page.keyboard.type("remember", { delay: 20 })
    await page.mouse.click(p.x + 600, p.y + 30)
    await settled()
    assert.equal((await state()).annots.find((a) => a.kind === "note")?.contents, "remember")
  })
  await test("right-click on a handle belongs to the shape", async () => {
    await prefs({ right: null })
    await page.keyboard.press("r")
    await box(60, 200)
    const h = await page.locator('[data-handle="-1,0"]').boundingBox()
    await page.mouse.click(h.x + h.width / 2, h.y + h.height / 2, { button: "right" })
    await page.getByRole("menuitem", { name: "Duplicate", exact: true }).waitFor()
    assert.equal(await page.getByRole("menuitem", { name: "Delete Page" }).count(), 0)
    await page.keyboard.press("Escape")
  })
  await test("fields stay in sight while the next one is drawn", async () => {
    await prefs({ right: "form" })
    const pick = (name) => page.locator("[data-panel]").getByRole("radio", { name }).click()
    await pick(/^Text/)
    await box(60, 320, 200, 30)
    await pick(/^Check/)
    const label = page.locator("[data-field-id]").first()
    assert.ok(await label.isVisible())
    const before = await label.boundingBox()
    await box(80, 325, 20, 20)
    assert.deepEqual(await label.boundingBox(), before)
    assert.equal((await state()).fields.length, 2)
  })
  await test("page labels: nothing changed, nothing lost", async () => {
    const id = (await state()).active
    const ranges = [{ from: 0, style: "roman", start: 1 }, { from: 2, style: "decimal", start: 1 }, { from: 5, style: "none", prefix: "Back" }]
    await t.call("page.set_labels", { doc: id, ranges })
    const labels = () => t.call("page.labels", { doc: id })
    const was = await labels()
    assert.deepEqual(was, ["i", "ii", "1", "2", "3", "Back"])
    const apply = () => titled("Page Labels").getByRole("button", { name: "Apply" }).click()
    await command("Page Labels")
    await page.waitForTimeout(200)
    await shot("labels")
    await apply()
    await settled()
    assert.deepEqual(await labels(), was)
    await command("Page Labels")
    await page.waitForTimeout(200)
    await titled("Page Labels").getByLabel("Part", { exact: true }).click()
    await page.getByRole("option", { name: "Pages 3 to 5" }).click()
    await titled("Page Labels").getByLabel("Prefix").fill("A-")
    await apply()
    await settled()
    assert.deepEqual(await labels(), ["i", "ii", "A-1", "A-2", "A-3", "Back"])
  })
  await test("organize pages: Ctrl+A at once, and every button in a small window", async () => {
    await page.setViewportSize({ width: 940, height: 600 })
    await prefs({ right: "pages", left: "thumbnails" })
    await settled()
    await page.keyboard.press("Control+a")
    assert.equal(await page.locator('[role=option][aria-selected=true]').count() > 0, true)
    await shot("organize-small")
    const bar = await page.locator("main [data-header]").first().boundingBox()
    for (const name of ["Rotate Left", "Delete Pages", "Smaller", "Done"]) {
      const b = await page.locator("main").getByRole("button", { name }).boundingBox()
      assert.ok(b.x >= bar.x && b.x + b.width <= bar.x + bar.width && b.y >= bar.y && b.y + b.height <= bar.y + bar.height, `${name} is inside the bar`)
    }
    const buttons = await page.locator("main [data-header] button").evaluateAll((l) => l.map((e) => { const b = e.getBoundingClientRect(); return [b.left, b.right, b.top, b.bottom] }))
    buttons.forEach((a, i) => buttons.slice(i + 1).forEach((b) => assert.ok(a[1] <= b[0] || b[1] <= a[0] || a[3] <= b[2] || b[3] <= a[2], "no two buttons overlap")))
    await page.setViewportSize({ width: 1440, height: 900 })
    await prefs({ right: null })
  })
  await test("a file another program has changed is not overwritten unasked", async () => {
    await open("rotated.pdf")
    await page.keyboard.press("r")
    await box()
    await page.waitForTimeout(50)
    copyFileSync(at("form.pdf"), at("rotated.pdf"))
    await page.keyboard.press("Control+s")
    await titled("Replace the Newer File?").waitFor()
    await shot("changed")
    await page.getByRole("button", { name: "Cancel" }).click()
    await settled()
    assert.equal(await dirty(), true)
    await page.keyboard.press("Control+s")
    await titled("Replace the Newer File?").getByRole("button", { name: "Replace" }).click()
    await settled()
    assert.equal(await dirty(), false)
    await page.keyboard.press("r")
    await box(200, 60)
    await page.keyboard.press("Control+s")
    await settled()
    assert.equal(await dirty(), false)
    t.problems.length = 0
  })
  await test("batch: a file nothing can be read from has failed", async () => {
    mkdirSync(at("out"))
    const run = (path, steps) => t.call("batch.run", { files: [{ path }], dir: at("out"), name: "{name}", format: "pdf", options: {}, steps })
    const steps = [{ command: "decor.bates", args: { position: "br", digits: 6 } }]
    const [bad] = await run(at("damaged.pdf"), steps)
    assert.match(bad.error ?? "", /damaged/)
    assert.equal(bad.bates, null)
    assert.deepEqual(readdirSync(at("out")), [])
    const [good] = await run(at("report.pdf"), steps)
    assert.equal(good.error, null)
  })
  await test("blurring one spot over and over never gets slower", async () => {
    await open("report.pdf")
    const id = (await state()).active
    const blur = async () => {
      const from = performance.now()
      await t.call("redact.effect", { doc: id, page: 0, rect: [100, 100, 200, 180], effect: "blur", strength: 50 })
      return performance.now() - from
    }
    const times = []
    for (let i = 0; i < 40; i++) times.push(await blur())
    const typical = (l) => [...l].sort((a, b) => a - b)[l.length >> 1]
    assert.ok(typical(times.slice(-9)) < 4 * typical(times.slice(0, 9)), times.map(Math.round).join())
    await t.call("doc.close", { doc: id })
    await page.reload()
    await page.locator("h1").waitFor()
  })
  await test("closing during an export asks, stops it and leaves nothing half-done", async () => {
    await open("report.pdf")
    mkdirSync(at("pictures"))
    const id = (await state()).active
    const export_ = () => page.evaluate(([doc, dir, dpi]) => {
      const job = "job-test"
      app.set((s) => ({ jobs: [...s.jobs, { id: job, doc, label: "Exporting", done: 0, total: 0 }] }))
      void app.call("export.images", { doc, dir, name: "{name} {page}", format: "png", dpi, job }).catch(() => {}).then(() => app.set((s) => ({ jobs: s.jobs.filter((j) => j.id !== job) })))
    }, [id, at("pictures"), DPI])
    assert.equal(await dirty(), false)
    await export_()
    await page.waitForTimeout(150)
    await page.keyboard.press("Control+w")
    const question = titled("Stop What Is Still Running?")
    await question.waitFor()
    await shot("stop")
    await question.getByRole("button", { name: "Cancel" }).click()
    assert.equal((await state()).active, id, "the tab stays")
    if (await page.evaluate(() => app.get().jobs.length)) {
      await page.keyboard.press("Control+w")
      await question.getByRole("button", { name: "Stop" }).click()
      await page.waitForFunction((id) => !app.get().tabs.some((t) => t.id === id), id, { timeout: 15000 })
      await page.waitForFunction(() => !app.get().jobs.length, null, { timeout: 15000 })
      assert.deepEqual(readdirSync(at("pictures")), [])
    } else assert.fail("the export was over before it could be stopped")
    t.problems.length = 0
  })
  await test("a command typed in haste still runs", async () => {
    for (let i = 0; i < 10; i++) {
      await page.keyboard.press("Control+k")
      await page.locator("[cmdk-input]").fill("about feiye")
      await page.keyboard.press("Enter")
      await page.getByText("Free software under").waitFor()
      await page.keyboard.press("Escape")
      await page.getByRole("dialog").waitFor({ state: "detached" })
    }
  })
  await test("messages are in sight under the rules of the finished app", async () => {
    const { csp, dangerousDisableAssetCspModification: kept = [] } = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8")).app.security
    const rules = csp.replace("connect-src", "connect-src 'self'").replace("style-src", kept === true || kept.includes("style-src") ? "style-src" : "style-src 'nonce-1'")
    const other = await t.browser.newPage({ viewport: { width: 1280, height: 860 } })
    try {
      const blocked = []
      other.on("console", (m) => m.text().includes("Content Security Policy") && blocked.push(m.text()))
      await other.route(`${t.url}/`, async (r) => {
        const answer = await r.fetch()
        await r.fulfill({ response: answer, headers: { ...answer.headers(), "content-security-policy": rules } })
      })
      await other.goto(`${t.url}/`)
      await other.locator("h1").waitFor()
      await other.keyboard.press("Control+k")
      await other.locator("[cmdk-input]").fill("Check for Updates")
      await other.keyboard.press("Enter")
      const message = other.locator("[data-sonner-toast]")
      await message.waitFor({ state: "attached" })
      await other.waitForTimeout(600)
      const b = await message.boundingBox()
      assert.ok(b.y >= 0 && b.y + b.height <= 860 && b.width < 600, `the message is at ${JSON.stringify(b)}`)
      assert.deepEqual(blocked, [])
    } finally {
      await other.close()
    }
  })
  await test("an answer that never comes stops nothing else", async () => {
    await open("form.pdf")
    await page.route("**/cmd/annot.add", async (r) => void (await r.fetch()))
    await page.keyboard.press("r")
    await box()
    assert.equal(await page.getByTestId("preview").count(), 1)
    await page.getByText("The last change is taking unusually long").waitFor({ timeout: 25000 })
    await page.getByTestId("preview").waitFor({ state: "detached" })
    await shot("late")
    await page.waitForFunction(() => { const s = app.get(); return s.tabs.find((t) => t.id === s.active).annots?.some((a) => a.kind === "square") })
    await page.keyboard.press("Control+s")
    await settled()
    assert.equal(await dirty(), false)
    await page.unroute("**/cmd/annot.add")
  })
  await test("turning a page never stretches it", async () => {
    await page.reload()
    await page.waitForFunction(() => window.app)
    await open("report.pdf")
    const asked = []
    let last = 0
    const quiet = async () => { while (performance.now() - last < 700) await page.waitForTimeout(100) }
    await page.route("**/cmd/page.*", async (r) => {
      const url = r.request().url()
      last = performance.now()
      if (url.endsWith("page.render")) asked.push(JSON.parse(r.request().postData()))
      if (/render|geometry/.test(url)) await new Promise((ok) => setTimeout(ok, 250))
      if (!url.endsWith("page.geometry")) return r.continue()
      const response = await r.fetch()
      asked.length = 0
      await r.fulfill({ response })
    })
    const watch = () => page.evaluate(() => {
      window.worst = 1
      window.watching = true
      const look = () => {
        for (const c of document.querySelectorAll("main [data-page] > canvas:first-of-type")) {
          if (!c.offsetWidth || c.width === 300) continue
          const k = c.offsetWidth / c.offsetHeight / (c.width / c.height)
          window.worst = Math.max(window.worst, k, 1 / k)
        }
        if (window.watching) requestAnimationFrame(look)
      }
      look()
    })
    const ratio = async () => { const b = await first(); return b.width / b.height }
    const upright = await ratio()
    for (const [how, turn] of [
      ["the view", () => page.getByRole("button", { name: "Rotate View Clockwise" }).click()],
      ["the page", () => page.evaluate(() => app.view({ turns: 0 })).then(quiet).then(() => ((asked.length = 0), command("Rotate Pages Right")))],
      ["undoing it", () => page.keyboard.press("Control+z")],
    ]) {
      await quiet()
      await watch()
      asked.length = 0
      await turn()
      await page.waitForTimeout(1100)
      const [worst, now] = [await page.evaluate(() => ((window.watching = false), window.worst)), await ratio()]
      assert.ok(worst < 1.02, `${how}: stretched ${worst.toFixed(2)} times`)
      assert.ok(how === "undoing it" ? Math.abs(now - upright) < 0.01 : Math.abs(now - 1 / upright) < 0.01, `${how}: ${now}`)
      const drawn = asked.filter((a) => a.page === 0 && a.tile && a.packed).map((a) => a.tile[2] / a.tile[3])
      if (how !== "the view") assert.ok(drawn.length && Math.abs(drawn[0] - now) < 0.02, `${how}: drawn as ${drawn}`)
    }
    await quiet()
    await page.unroute("**/cmd/page.*")
  })
  await test("drawing tools stay on the page", async () => {
    const cursor = (x, y) => page.evaluate(([x, y]) => getComputedStyle(document.elementFromPoint(x, y)).cursor, [x, y])
    for (const tool of ["snapshot", "square", "ink", "zoom", "note"]) {
      await page.evaluate((tool) => app.set({ tool }), tool)
      const p = await first()
      assert.equal(await cursor(p.x + 60, p.y + 60), tool === "zoom" ? "zoom-in" : "crosshair", tool)
      assert.match(await cursor(p.x - 8, p.y + 60), /auto|default/, `${tool} beside the page`)
    }
    await page.evaluate(() => app.set({ tool: "snapshot" }))
    const p = await first()
    await page.mouse.move(p.x + 80, p.y + 60)
    await page.mouse.down()
    await page.mouse.move(p.x - 12, p.y + 160, { steps: 5 })
    const layer = page.locator('main [data-page="0"] [data-testid=tool-layer]').first()
    assert.equal(await layer.evaluate((e) => getComputedStyle(e).cursor), "default")
    const box = await page.getByTestId("preview").locator("rect").boundingBox()
    assert.ok(box.x >= p.x - 1, "the frame ends at the edge of the page")
    await page.mouse.move(p.x + 20, p.y + 160, { steps: 5 })
    assert.equal(await layer.evaluate((e) => getComputedStyle(e).cursor), "crosshair")
    await page.keyboard.press("Escape")
    await page.mouse.up()
    await page.evaluate(() => app.set({ tool: "select" }))
  })
  await test("the pointer shows what can be clicked", async () => {
    const wrong = () => page.evaluate(() => [...document.querySelectorAll('button, label:has(input), [role=tab], [role=radio], [role=checkbox], [role=combobox], [role^=menuitem], [role=option]')]
      .filter((e) => e.getClientRects().length && !e.disabled && getComputedStyle(e).pointerEvents !== "none" && !e.matches("input") && getComputedStyle(e).cursor !== "pointer")
      .map((e) => e.getAttribute("aria-label") ?? e.textContent))
    await prefs({ right: "comment" })
    assert.deepEqual(await wrong(), [], "window and panels")
    await page.getByRole("menuitem", { name: "File", exact: true }).click()
    await page.getByRole("menuitem", { name: /^Open/ }).waitFor()
    assert.deepEqual(await wrong(), [], "menu")
    await page.keyboard.press("Escape")
    await page.keyboard.press("Control+p")
    await titled("Print").getByRole("combobox").first().click()
    await page.getByRole("option").first().waitFor()
    assert.deepEqual(await wrong(), [], "dialog and list")
    await page.keyboard.press("Escape")
    await page.keyboard.press("Escape")
    await page.getByRole("dialog").waitFor({ state: "detached" })
    await page.evaluate(() => app.set({ tool: "hand" }))
    await settled()
    const p = await first()
    const cursor = () => page.evaluate(([x, y]) => getComputedStyle(document.elementFromPoint(x, y)).cursor, [p.x + 20, p.y + 40])
    await page.mouse.move(p.x + 20, p.y + 40)
    assert.equal(await cursor(), "grab")
    await page.mouse.down()
    assert.equal(await cursor(), "grabbing")
    await page.mouse.up()
    await page.evaluate(() => app.set({ tool: "select" }))
  })
  await test("merging says merge from start to finish", async () => {
    await page.reload()
    await page.waitForFunction(() => window.app)
    await open("report.pdf")
    await open("rotated.pdf")
    await command("Merge PDFs and Files")
    const box = page.getByRole("dialog", { name: "Merge PDFs and Files" })
    await box.getByRole("button", { name: "Add Open Files" }).click()
    await box.getByRole("button", { name: "Merge", exact: true }).click()
    await page.getByRole("tab", { name: "Merged.pdf" }).waitFor()
  })
  await test("an update stays inside the app", async () => {
    await page.reload()
    await page.waitForFunction(() => window.app)
    await open("report.pdf")
    await open("form.pdf")
    await page.keyboard.press("r")
    await box()
    const paths = () => page.evaluate(() => app.get().tabs.map((t) => t.doc.path))
    const both = await paths()
    await page.evaluate(() => {
      const log = (window.steps = [])
      const update = {
        version: "9.9.9", notes: "Fixes.",
        download: async () => void log.push(`download, ${app.get().tabs.length} open`),
        install: async () => {
          log.push(`install, ${app.get().tabs.length} open`)
          window.kept = (await app.call("settings.get")).reopen
          throw new Error("no")
        },
      }
      app.host.checkUpdate = async () => update
      return app.checkForUpdate(false)
    })
    assert.equal((await state()).dialog, undefined)
    assert.deepEqual(await page.evaluate(() => steps), ["download, 2 open"])
    await page.getByText("Version 9.9.9 is ready").waitFor()
    await page.waitForTimeout(500)
    await shot("update")
    await page.getByRole("button", { name: "Update", exact: true }).click()
    const dialog = titled("Version 9.9.9 is ready")
    await dialog.getByRole("button", { name: "Update Now" }).click()
    await titled(/unsaved|save/i).getByRole("button", { name: "Cancel" }).click()
    await settled()
    assert.deepEqual(await paths(), both)
    assert.deepEqual(await page.evaluate(() => steps.filter((s) => s.startsWith("install"))), [])
    await dialog.getByRole("button", { name: "Update Now" }).click()
    await titled(/unsaved|save/i).getByRole("button", { name: /^Save/ }).click()
    await page.getByText("The update could not be installed").waitFor()
    assert.equal(await page.evaluate(() => steps.at(-1)), "install, 0 open")
    assert.deepEqual(await page.evaluate(() => kept), { version: "9.9.9", paths: both, active: both[1] })
    assert.deepEqual(await paths(), both)
    assert.equal(await page.evaluate(() => app.call("settings.get").then((s) => s.reopen)), undefined)
  })
  await test("updates can be turned off from their own notice", async () => {
    await page.reload()
    await page.waitForFunction(() => window.app)
    const offer = (during = false) => page.evaluate((during) => {
      const update = { version: "9.9.9", notes: "", install: async () => {}, download: async () => void (during && app.set((s) => ({ prefs: { ...s.prefs, update_check: false } }))) }
      app.host.checkUpdate = async () => update
      return app.checkForUpdate(false)
    }, during)
    const saved = () => page.evaluate(() => app.call("settings.get").then((s) => s.update_check))
    const notice = page.getByText("Version 9.9.9 is ready")
    await offer()
    await notice.waitFor()
    const quiet = page.getByLabel("Don't Show Again")
    assert.equal(await quiet.isChecked(), false)
    await quiet.click()
    await settled()
    await shot("update-quiet")
    assert.equal(await saved(), false)
    await page.getByRole("button", { name: "Later" }).click()
    await notice.waitFor({ state: "detached" })
    await command("Get Updates Automatically")
    assert.equal(await saved(), true)
    await offer(true)
    await settled()
    assert.equal(await notice.count(), 0)
  })
  await test("lockdown keeps the app offline until it is turned off", async () => {
    await page.reload()
    await page.waitForFunction(() => window.app)
    await open("report.pdf")
    const sign = page.getByRole("button", { name: "Lockdown is on" })
    assert.equal(await sign.count(), 0)
    await Promise.all([page.getByText("Feiye makes no connections to the internet.").waitFor(), command("Lockdown Mode")])
    await sign.waitFor()
    const stamp = () => page.evaluate(() => app.call("sign.timestamp", { doc: app.get().active, path: "x.pdf", url: "http://127.0.0.1:9/" }).then(() => "", (e) => e.code))
    assert.equal(await stamp(), "lockdown")
    await settled()
    t.problems.length = 0
    await page.evaluate(() => app.dialog({ kind: "settings" }))
    const settings = titled("Settings")
    await settings.getByRole("tab", { name: "Privacy and Updates" }).click()
    assert.ok(await settings.getByLabel("Get Updates Automatically").isDisabled())
    const box = settings.getByLabel("Lockdown Mode")
    assert.ok(await box.isChecked())
    await box.click()
    await titled("Turn Off Lockdown?").getByRole("button", { name: "Cancel" }).click()
    assert.ok(await box.isChecked())
    await page.reload()
    await sign.click()
    await titled("Turn Off Lockdown?").getByRole("button", { name: "Turn Off" }).click()
    await sign.waitFor({ state: "detached" })
    assert.equal(await page.evaluate(() => app.call("settings.get").then((s) => s.lockdown)), false)
  })
  await test("becoming the default PDF app is offered once", async () => {
    const offer = (isDefault) => page.evaluate((isDefault) => {
      const real = app.host.call
      window.calls = []
      app.host.call = (command, args) => {
        if (command.startsWith("platform.")) calls.push(command)
        return command === "platform.info" ? Promise.resolve({ default_pdf_app: isDefault }) : command === "platform.set_default_app" ? Promise.resolve() : real(command, args)
      }
      window.offered = app.offerDefault().finally(() => (app.host.call = real))
    }, isDefault)
    const calls = () => page.evaluate(() => offered.then(() => calls))
    const question = titled("Open PDFs with Feiye?")
    for (const [button, after] of [["Cancel", []], ["Make Default", ["platform.set_default_app"]]]) {
      await page.evaluate(() => app.set((s) => ({ prefs: { ...s.prefs, asked_default: false } })))
      await offer(false)
      await question.getByRole("button", { name: button }).click()
      assert.deepEqual(await calls(), ["platform.info", ...after])
      await settled()
      assert.equal(await page.evaluate(() => app.call("settings.get").then((s) => s.asked_default)), true)
      await offer(false)
      assert.deepEqual(await calls(), [])
    }
    await page.evaluate(() => app.set((s) => ({ prefs: { ...s.prefs, asked_default: false } })))
    await offer(true)
    assert.deepEqual(await calls(), ["platform.info"])
    assert.equal(await question.count(), 0)
  })
  await test("every setting has its section in the settings file", async () => {
    await page.evaluate(() => app.call("settings.set", app.get().prefs))
    const file = JSON.parse(readFileSync(at("data/settings.json"), "utf8"))
    assert.equal(file.other, undefined)
    assert.equal(file.appearance.theme, await page.evaluate(() => app.get().prefs.theme))
  })
  await test("the new version opens what the old one had open", async () => {
    await page.reload()
    await page.waitForFunction(() => window.app)
    const [report, form, rotated] = ["report", "form", "rotated"].map((f) => at(`${f}.pdf`))
    const start = (version) => page.evaluate(async ([version, paths, asked]) => {
      await app.call("settings.set", { reopen: { version, paths, active: paths[0] } })
      await app.openAgain(asked)
      const s = app.get()
      return [s.tabs.map((t) => t.doc.path), s.tabs.find((t) => t.id === s.active).doc.path]
    }, [version, [report, form], [rotated]])
    assert.deepEqual(await start("dev"), [[report, form], report])
    assert.deepEqual(await start("9.9.9"), [[report, form, rotated], rotated])
  })
} finally {
  await t.finish()
}
