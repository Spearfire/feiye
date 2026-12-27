// Replays mistakes that testers once found while reading, typing and drawing.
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
const tmp = mkdtempSync(join(tmpdir(), "feiye-edit-"))
const shots = process.env.SHOTS
const port = process.env.PORT ?? "4393"
const exe = process.env.DEVSERVER ?? join(root, "target/debug/feiye-devserver")
for (const f of ["report", "form", "rotated", "damaged"]) copyFileSync(join(root, `tests/fixtures/${f}.pdf`), join(tmp, `${f}.pdf`))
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
    await shot(`fail-${name.slice(0, 20)}`)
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

const command = async (words) => {
  await page.keyboard.press("Control+k")
  await page.locator("[cmdk-input]").fill(words)
  await page.locator("[cmdk-item]").first().waitFor()
  await page.keyboard.press("Enter")
  await page.waitForTimeout(150)
}
const settled = () => page.waitForTimeout(350)
const sheet = async (n = 0) => (await page.locator(`[data-page="${n}"]`).boundingBox())
const annots = async () => (await state()).annots

try {
  for (let i = 0; ; i++) {
    try { await page.goto(`http://127.0.0.1:${port}`); break } catch (e) { if (i > 40) throw e; await new Promise((r) => setTimeout(r, 100)) }
  }
  await page.locator("h1").waitFor()

  await test("clicking the page keeps what was typed", async () => {
    await open("report.pdf")
    await page.keyboard.press("t")
    assert.equal((await state()).tool, "typewriter")
    const p = await sheet()
    await page.mouse.click(p.x + 120, p.y + 400)
    await page.getByTestId("inline-editor").waitFor()
    await page.waitForTimeout(80)
    await page.keyboard.type("Kept words")
    await page.mouse.click(p.x + 300, p.y + 550)
    await settled()
    assert.ok((await annots()).some((a) => a.contents === "Kept words"))
    await page.keyboard.press("Escape")
  })

  await test("double click edits a text box, Escape keeps it, long text grows the box", async () => {
    const a = (await annots()).find((a) => a.contents === "Kept words")
    const hit = await page.locator(`[data-annot="${a.id}"]`).boundingBox()
    await page.keyboard.press("Escape")
    await page.mouse.dblclick(hit.x + hit.width / 2, hit.y + hit.height / 2)
    const editor = page.getByTestId("inline-editor")
    await editor.waitFor()
    await page.waitForTimeout(80)
    await page.keyboard.type("One\nTwo\nThree\nFour\nFive")
    await page.keyboard.press("Escape")
    await settled()
    const b = (await annots()).find((x) => x.id === a.id)
    assert.match(b.contents, /^One\nTwo\nThree/)
    const tall = (r) => r[3] - r[1]
    assert.ok(tall(b.rect) > tall(a.rect) * 3, `${tall(a.rect)} -> ${tall(b.rect)}`)
  })

  await test("drawing stays on its page", async () => {
    await page.keyboard.press("Escape")
    await command("rectangle")
    const p = await sheet()
    await mouse([[p.x + p.width - 80, p.y + 300], [p.x + p.width + 60, p.y + 360]])
    await settled()
    const sq = (await annots()).find((a) => a.kind === "square")
    const g = (await state()).geometry[0]
    assert.ok(sq && sq.rect[2] <= g.crop[2] + 3 && sq.rect[0] >= 0, JSON.stringify(sq?.rect))
    const hit = await page.locator(`[data-annot="${sq.id}"]`).boundingBox()
    await mouse([[hit.x + 1, hit.y + 20], [hit.x + 300, hit.y - 1200]])
    await settled()
    const after = (await annots()).find((a) => a.id === sq.id)
    assert.ok(after.rect[3] <= g.crop[3] + 3 && after.rect[2] <= g.crop[2] + 3, JSON.stringify(after.rect))
  })

  await test("a double click ends a polygon without an extra corner", async () => {
    await page.keyboard.press("Escape")
    await command("polygon")
    const p = await sheet()
    await page.mouse.click(p.x + 100, p.y + 200)
    await page.mouse.click(p.x + 200, p.y + 200)
    await page.mouse.dblclick(p.x + 150, p.y + 280)
    await settled()
    assert.equal((await annots()).find((a) => a.kind === "polygon")?.points.length, 3)
  })

  await test("restyling several comments is one step", async () => {
    const before = (await annots()).map((a) => a.color)
    await page.keyboard.press("Escape")
    const ids = (await annots()).filter((a) => ["square", "polygon"].includes(a.kind)).map((a) => a.id)
    for (const [i, id] of ids.entries()) {
      const b = await page.locator(`[data-annot="${id}"]`).boundingBox()
      await page.mouse.click(b.x + 1, b.y + b.height * (i ? 0.02 : 0.5))
      if (!i) await page.keyboard.down("Shift")
    }
    await page.keyboard.up("Shift")
    const revision = (await state()).doc.revision
    await page.evaluate(([doc, ids]) => feiye.call("annot.update", { doc, ids, patch: { color: "#00aa00" } }), [(await state()).doc.id, ids])
    await page.keyboard.press("Control+z")
    await settled()
    assert.deepEqual((await annots()).map((a) => a.color), before)
    assert.ok(revision >= 0)
  })

  await test("stamps keep their own colour", async () => {
    await page.locator("[data-rail=right] button").first().click()
    await page.locator("[data-panel=right] [aria-label=approved i]").first().click()
    const p = await sheet()
    await page.mouse.click(p.x + p.width - 40, p.y + 500)
    await settled()
    const s = (await annots()).find((a) => a.kind === "stamp")
    const g = (await state()).geometry[0]
    assert.ok(s.rect[2] <= g.crop[2] + 1, "on the page")
    const [r, gr] = [parseInt(s.color?.slice(1, 3) ?? "0", 16), parseInt(s.color?.slice(3, 5) ?? "ff", 16)]
    assert.ok(gr > r, `green, not ${s.color}`)
  })

  await test("arrow keys scroll after using the layout menu", async () => {
    await page.keyboard.press("Escape")
    await page.getByRole("button", { name: "Page layout" }).click()
    await page.getByRole("menuitemcheckbox", { name: "Scrolling", exact: true }).click()
    await settled()
    const top = () => page.getByTestId("viewer").evaluate((e) => e.scrollTop)
    const a = await top()
    await page.keyboard.press("ArrowDown")
    await page.waitForTimeout(120)
    assert.ok((await top()) > a)
    assert.equal(await page.getByRole("menu").count(), 0)
  })

  await test("fit page shows one whole page", async () => {
    await page.keyboard.press("Control+2")
    await settled()
    await page.getByTestId("viewer").evaluate((e) => e.scrollTo({ top: e.scrollHeight * 0.45 }))
    await settled()
    await page.keyboard.press("Control+0")
    await settled()
    const v = await page.getByTestId("viewer").boundingBox()
    const p = await sheet((await state()).view.page)
    assert.ok(p.y >= v.y - 1 && p.y + p.height <= v.y + v.height + 1, JSON.stringify([p, v]))
  })

  await test("Page Down turns pages at any zoom, Page Up lands at the foot", async () => {
    await page.keyboard.press("Control+Home")
    // Windows glides to the top.
    await settled()
    await command("single page")
    await page.keyboard.press("Control+2")
    await settled()
    await page.evaluate(() => document.querySelector("[data-testid=viewer]").focus())
    for (let i = 0; i < 5 && (await state()).view.page === 0; i++) (await page.keyboard.press("PageDown"), await page.waitForTimeout(120))
    assert.equal((await state()).view.page, 1)
    await page.keyboard.press("PageUp")
    await settled()
    assert.equal((await state()).view.page, 0)
    const e = await page.getByTestId("viewer").evaluate((e) => [e.scrollTop + e.clientHeight, e.scrollHeight])
    assert.ok(e[0] >= e[1] - 3, String(e))
  })

  await test("each tab remembers its exact place", async () => {
    await command("scrolling")
    await page.keyboard.press("Control+2")
    await settled()
    await page.getByTestId("viewer").evaluate((e) => e.scrollTo({ top: 733 }))
    await settled()
    await open("form.pdf")
    await page.keyboard.press("Control+Tab")
    await settled()
    near(await page.getByTestId("viewer").evaluate((e) => e.scrollTop), 733, "scroll position")
  })

  await test("dragging a selection past the edge scrolls", async () => {
    await page.getByTestId("viewer").evaluate((e) => e.scrollTo({ top: 0 }))
    await settled()
    const v = await page.getByTestId("viewer").boundingBox()
    const p = await sheet()
    await page.mouse.move(p.x + 100, p.y + 120)
    await page.mouse.down()
    await page.mouse.move(p.x + 200, v.y + v.height - 40, { steps: 4 })
    await page.mouse.move(p.x + 200, v.y + v.height + 6, { steps: 3 })
    await page.waitForTimeout(900)
    await page.mouse.up()
    assert.ok((await page.getByTestId("viewer").evaluate((e) => e.scrollTop)) > 200)
    assert.ok((await state()).selection)
    const still = await page.getByTestId("viewer").evaluate((e) => e.scrollTop)
    await page.waitForTimeout(150)
    assert.equal(await page.getByTestId("viewer").evaluate((e) => e.scrollTop), still, "stops with the button")
  })

  await test("typing in a form field is saved, not lost, on closing", async () => {
    await page.keyboard.press("Control+Tab")
    await settled()
    const f = page.locator("input[data-field]").first()
    await f.click()
    await page.keyboard.type("Half typed")
    await page.keyboard.press("Control+w")
    await page.locator("[role=dialog], [role=alertdialog]").getByRole("button", { name: "Save", exact: true }).waitFor()
    assert.ok((await state()).fields.some((f) => f.value?.includes("Half typed")), JSON.stringify((await state()).fields.map((f) => [f.name, f.value])))
    await page.getByRole("button", { name: "Cancel" }).click()
    await f.click()
    await page.keyboard.press("End")
    await page.keyboard.type(" more")
    await page.keyboard.press("Control+s")
    await settled()
    const s = await state()
    assert.ok(!s.doc.dirty && s.fields.some((f) => f.value?.includes("Half typed") && f.value.endsWith(" more")))
  })

  await test("field properties stay open when refused, and accept -2.5", async () => {
    const s = await state()
    const [a, b] = s.fields.filter((f) => f.kind === "text")
    await page.evaluate((id) => feiye.dialog({ kind: "field", id }), a.id)
    await page.getByLabel("Name", { exact: true }).fill("")
    await page.getByRole("button", { name: "Save", exact: true }).click()
    await settled()
    assert.equal((await state()).dialog, "field")
    problems.length = 0
    await page.getByLabel("Name", { exact: true }).fill(a.name)
    await page.getByRole("tab", { name: "Format" }).click()
    await page.getByRole("combobox", { name: "Format" }).click()
    await page.getByRole("option", { name: "Number", exact: true }).click()
    await page.getByLabel("Lowest").pressSequentially("-2.5")
    assert.equal(await page.getByLabel("Lowest").inputValue(), "-2.5")
    await page.getByRole("button", { name: "Save", exact: true }).click()
    await settled()
    assert.deepEqual((await state()).fields.find((f) => f.name === a.name).range, [-2.5, null])
    assert.ok(b)
  })

  await test("changing limits never drops the password to open", async () => {
    await page.evaluate(() => feiye.dialog({ kind: "protect" }))
    await page.getByLabel("Password to open").fill("open sesame 1")
    await page.getByLabel("Repeat it").fill("open sesame 1")
    await page.getByRole("button", { name: "Protect", exact: true }).click()
    await settled()
    await page.keyboard.press("Control+s")
    await settled()
    await page.evaluate(() => feiye.dialog({ kind: "protect" }))
    await page.getByText("This document has a password to open").waitFor()
    await page.getByRole("checkbox", { name: "Limit what others can do" }).click()
    await page.getByLabel("Permissions password").fill("owner 1")
    assert.ok(await page.getByRole("button", { name: "Protect", exact: true }).isDisabled())
    await page.getByRole("button", { name: "Remove protection" }).click()
    await settled()
    assert.ok((await state()).doc.dirty, "saving is needed")
    await page.keyboard.press("Control+s")
    await settled()
    assert.equal((await state()).doc.security, null)
  })

  await test("shortcuts work while organizing pages", async () => {
    await page.keyboard.press("Control+Tab")
    await command("organize pages")
    await page.locator("[role=option]").nth(1).click()
    await page.keyboard.press("Delete")
    await settled()
    const n = (await state()).doc.page_count
    await page.keyboard.press("Control+z")
    await settled()
    assert.equal((await state()).doc.page_count, n + 1)
    await page.keyboard.press("Control+Tab")
    await settled()
    assert.ok(await page.locator("[role=listbox][aria-label=Pages]").count(), "every tab organizes")
    await page.getByRole("button", { name: "Done" }).click()
  })

  await test("right click offers what fits the place", async () => {
    await page.keyboard.press("Control+Tab")
    await settled()
    const p = await page.locator("[data-page]").first().boundingBox()
    await page.mouse.click(p.x + 20, Math.max(p.y, 160) + 60, { button: "right" })
    await page.getByRole("menu").waitFor()
    assert.ok((await page.getByRole("menuitem").count()) > 3)
    await page.keyboard.press("Escape")
    await page.locator("[data-bar=tabs] [role=tab]").nth(1).click({ button: "right" })
    await page.getByRole("menuitem", { name: "Close others" }).waitFor()
    await page.keyboard.press("Escape")
  })

  await test("searching twice marks matches once", async () => {
    await page.locator("[data-rail=right] button").nth(5).click()
    const marks = async () => (await annots()).filter((a) => a.kind === "redact").length
    await page.getByLabel("Words to find").fill("jane")
    await page.getByRole("button", { name: "Mark matches" }).click()
    await page.getByText("marked. Review them").waitFor()
    await settled()
    const n = await marks()
    assert.ok(n > 0)
    await page.getByRole("button", { name: "Mark matches" }).click()
    await page.waitForTimeout(700)
    assert.equal(await marks(), n)
  })

  await test("a damaged file still opens", async () => {
    await page.evaluate((p) => feiye.open(p), join(tmp, "damaged.pdf"))
    await settled()
    assert.match((await state()).doc.name, /damaged/)
    assert.ok(await page.locator("[data-bar=tools]").count())
    await page.getByText("This page could not be displayed").first().waitFor()
    problems.length = 0
  })
} finally {
  await browser.close()
  server.kill()
  rmSync(tmp, { recursive: true, force: true })
}
console.log(failed ? `\n${failed} failed` : "\nall passed")
process.exit(failed ? 1 : 0)
