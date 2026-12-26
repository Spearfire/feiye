// Split view, redaction warnings, batches, calibration and accessibility, by mouse and keyboard.
// Build first: `npm run build` here and `cargo build -p feiye-devserver` at the root.
import assert from "node:assert/strict"
import { start } from "./harness.mjs"

const t = await start(["report", "form", "rotated"])
const { page, test, open, state, command, settled, mouse, shot } = t
const near = (a, b, what, by = 1) => assert.ok(Math.abs(a - b) <= by, `${what}: ${a} and ${b}`)
const pane = (side) => page.getByRole("region", { name: `${side} pane` })

try {
  await test("split view: two places of one document", async () => {
    await open("report.pdf")
    await page.keyboard.press("Control+\\")
    await settled()
    const [l, r] = [await pane("Left").boundingBox(), await pane("Right").boundingBox()]
    near(l.width, r.width, "both halves are equal")
    near(l.y, r.y, "and level")
    const right = pane("Right").getByTestId("viewer")
    await right.hover()
    await page.mouse.wheel(0, 2500)
    await settled()
    let s = await state()
    assert.equal(s.view.page, 0, "the pane in use has not moved")
    assert.ok(s.split.view.page >= 2, `the other has: ${s.split.view.page}`)
    // Clicking swaps which one the toolbar talks about, and nothing moves.
    const top = await right.evaluate((e) => e.scrollTop)
    await right.click({ position: { x: 20, y: 200 } })
    await settled()
    s = await state()
    assert.equal(s.split.side, "left")
    assert.ok(s.view.page >= 2)
    near(await right.evaluate((e) => e.scrollTop), top, "scroll position")
    await page.keyboard.press("Control+1")
    await settled()
    s = await state()
    assert.equal(s.view.zoom, 1)
    assert.equal(s.split.view.fit, "width", "the other pane keeps its zoom")
    await shot("split")
  })
  await test("split view: another document, drawn on with the first click", async () => {
    const first = (await state()).active
    await open("form.pdf")
    let s = await state()
    assert.notEqual(s.active, first)
    assert.equal(s.split.id, first)
    await page.keyboard.press("r")
    const p = await pane("Left").locator('[data-page="0"]').boundingBox()
    await mouse([[p.x + 60, p.y + 200], [p.x + 160, p.y + 280]])
    await settled()
    s = await state()
    assert.equal(s.active, first, "the drag went to the pane under it")
    assert.equal(s.annots.filter((a) => a.kind === "square").length, 1)
    await page.keyboard.press("F6")
    assert.equal((await state()).split.id, first)
    await shot("split-two")
    await pane("Right").getByRole("button", { name: "Close this pane" }).click()
    await settled()
    s = await state()
    assert.equal(s.split, null)
    assert.equal(s.active, first)
    assert.equal(await page.getByTestId("viewer").count(), 1)
  })
  await test("saving with redactions only marked asks first", async () => {
    await open("rotated.pdf")
    const id = (await state()).active
    const made = await t.call("annot.add", { doc: id, annots: [{ page: 0, kind: "redact", rect: [60, 400, 260, 440], color: "#dc2626", fill: "#000000" }] })
    assert.equal(made.length, 1, JSON.stringify(made))
    await page.evaluate((id) => feiye.refresh(id), id)
    await page.keyboard.press("Control+s")
    await page.getByRole("dialog").waitFor()
    assert.match(await page.getByRole("dialog").innerText(), /Apply 1 redaction before saving\?/)
    await shot("redactions")
    await page.getByRole("button", { name: "Cancel" }).click()
    await settled()
    assert.ok((await state()).doc.dirty, "nothing was saved")
    await page.keyboard.press("Control+s")
    await page.getByRole("button", { name: "Apply and save" }).click()
    await page.waitForTimeout(700)
    const s = await state()
    assert.equal(s.doc.dirty, false)
    assert.equal(s.annots.filter((a) => a.kind === "redact").length, 0)
  })
} finally {
  await t.finish()
}
