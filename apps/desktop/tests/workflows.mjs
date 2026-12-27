// Whole jobs through the command table, checked with independent tools (qpdf, poppler).
// Needs `cargo build -p feiye-devserver`, qpdf and poppler-utils.
import assert from "node:assert/strict"
import { createServer } from "node:http"
import { execFileSync, spawn } from "node:child_process"
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

const root = fileURLToPath(new URL("../../..", import.meta.url))
const tmp = mkdtempSync(join(tmpdir(), "feiye-flow-"))
const at = (n) => join(tmp, n)
const port = process.env.PORT ?? "4392"
const server = spawn(process.env.DEVSERVER ?? join(root, "target/debug/feiye-devserver"), [".", port], { cwd: root, env: { ...process.env, FEIYE_DATA: at("data") }, stdio: "ignore" })
const post = (c, a) => fetch(`http://127.0.0.1:${port}/cmd/${c}`, { method: "POST", body: JSON.stringify(a ?? {}) })
async function run(c, a) {
  const r = await post(c, a)
  const v = await r.json()
  if (!r.ok) throw new Error(`${c}: ${v.code}: ${v.message}`)
  return v
}
const refused = async (c, a) => { const r = await post(c, a); assert.ok(!r.ok, `${c} should be refused`); return (await r.json()).code }
const pixels = async (c, a) => new Uint8Array(await (await post(c, a)).arrayBuffer(), 8)
const text = (f, ...o) => execFileSync("pdftotext", [...o, f, "-"], { encoding: "utf8" })
const check = (f, ...o) => execFileSync("qpdf", ["--check", ...o, f], { encoding: "utf8" })
const open = async (f, password) => {
  copyFileSync(join(root, "tests/fixtures", f), at(f))
  return (await run("doc.open", { path: at(f), password })).id
}
const saveAs = async (doc, name) => { await run("doc.save", { doc, path: at(name) }); return at(name) }
/** Every stream in the file, unpacked, to look for leftovers. */
const raw = (f) => { execFileSync("qpdf", ["--qdf", "--object-streams=disable", f, `${f}.qdf`]); return readFileSync(`${f}.qdf`, "latin1") }

let failed = 0
async function test(name, f) {
  try { await f(); console.log(`ok    ${name}`) } catch (e) { failed++; console.log(`FAIL  ${name}\n      ${String(e.stderr ?? e.message).split("\n").slice(0, 10).join("\n      ")}`) }
}
try {
  for (let i = 0; i < 50; i++) { try { await run("doc.list"); break } catch { await new Promise((r) => setTimeout(r, 100)) } }

  await test("redaction removes text for good", async () => {
    const doc = await open("report.pdf")
    const hits = await run("redact.find", { doc, patterns: ["email"] })
    assert.ok(hits.length > 6, `${hits.length} addresses found`)
    await run("annot.add", { doc, annots: hits.map((h) => ({ page: h.page, kind: "redact", fill: "#000000", quads: h.rects.map(([a, b, c, d]) => [[a, d], [c, d], [a, b], [c, b]]) })) })
    await run("redact.apply", { doc })
    const f = await saveAs(doc, "redacted.pdf")
    check(f)
    const t = text(f)
    assert.ok(!t.includes("jane@"), "address still in the text")
    assert.ok(t.includes("Feiye is a small, fast reader"), "other text survived")
    assert.ok(!raw(f).includes("jane"), "address still somewhere in the file")
  })
  for (const effect of ["blur", "pixelate"])
    await test(`${effect} destroys what it covers`, async () => {
      const doc = await open("report.pdf")
      const [hit] = await run("search.pages", { doc, query: "Section 1", pages: [0] }).catch(() => [{ rects: [[60, 730, 220, 790]] }])
      const [a, b, c, d] = hit?.rects?.[0] ?? [60, 730, 220, 790]
      const before = await pixels("page.render", { doc, page: 0, scale: 1, turns: 0, annotations: true })
      await run("redact.effect", { doc, page: 0, rect: [a - 4, b - 4, c + 4, d + 4], effect, strength: 70 })
      const after = await pixels("page.render", { doc, page: 0, scale: 1, turns: 0, annotations: true })
      let changed = 0
      for (let i = 0; i < before.length; i += 4) if (Math.abs(before[i] - after[i]) > 12) changed++
      assert.ok(changed > 200, `${changed} pixels changed`)
      const f = await saveAs(doc, `${effect}.pdf`)
      check(f)
      assert.ok(!text(f, "-l", "1").includes("Section 1"), "text still there")
    })
  await test("save ink prints lighter but keeps text dark", async () => {
    const doc = await open("report.pdf")
    const sum = async (extra) => {
      const p = await pixels("print.preview", { doc, side: 0, width: 600, settings: { printer: "pdf", layout: { type: "size", mode: "fit" }, ...extra } })
      let ink = 0, dark = 255
      for (let i = 0; i < p.length; i += 4) { const l = (p[i] + p[i + 1] + p[i + 2]) / 3; ink += 255 - l; dark = Math.min(dark, l) }
      return { ink, dark }
    }
    const [off, low, high, plain] = [await sum({}), await sum({ save_ink: "low" }), await sum({ save_ink: "high" }), await sum({ save_ink: "high", keep_text_dark: false })]
    assert.ok(off.ink > low.ink && low.ink > high.ink, `ink ${off.ink} ${low.ink} ${high.ink}`)
    assert.ok(high.ink > plain.ink && high.dark < 60, `text stays dark: ${high.dark}, without: ${plain.dark}`)
    console.log(`      ink used: low ${Math.round((low.ink / off.ink) * 100)}%, high ${Math.round((high.ink / off.ink) * 100)}%`)
  })
  await test("print to PDF: two per sheet, booklet and poster", async () => {
    const doc = await open("report.pdf")
    const pages = (f) => +/Pages:\s+(\d+)/.exec(execFileSync("pdfinfo", [f], { encoding: "utf8" }))[1]
    for (const [name, layout, n] of [["two", { type: "multiple", cols: 2, rows: 1 }, 3], ["booklet", { type: "booklet" }, 4], ["poster", { type: "poster", scale: 200 }, null]]) {
      const plan = await run("print.layout", { doc, settings: { printer: "pdf", layout } })
      await run("print.run", { doc, settings: { printer: "pdf", layout, output: at(`${name}.pdf`), dpi: 100 } })
      check(at(`${name}.pdf`))
      assert.equal(pages(at(`${name}.pdf`)), plan.sides)
      if (n) assert.equal(plan.sides, n, name)
      else assert.ok(plan.sides >= 24, `poster sides ${plan.sides}`)
    }
  })
  await test("password protection locks the file and keeps locking it", async () => {
    const doc = await open("report.pdf")
    await run("security.set", { doc, open_password: "correct horse battery", owner_password: "another long one", permissions: { print: "none", change: "none", copy: false, accessibility: true }, algorithm: "aes256" })
    const f = at("locked.pdf")
    // Work on a copy: opening a file that is already open just returns to it.
    copyFileSync(await saveAs(doc, "original.pdf"), f)
    assert.match(check(f, "--password=correct horse battery"), /AESv3/)
    assert.throws(() => execFileSync("pdftotext", [f, "-"], { stdio: "pipe" }))
    assert.equal(await refused("doc.open", { path: f }), "password_required")
    assert.equal(await refused("doc.open", { path: f, password: "nope" }), "bad_password")
    const user = (await run("doc.open", { path: f, password: "correct horse battery" })).id
    await refused("annot.add", { doc: user, annots: [{ page: 0, kind: "note", rect: [10, 10, 30, 30] }] })
    await refused("text.copy", { doc: user, ranges: [[0, 0, 5]] })
    copyFileSync(f, at("locked2.pdf"))
    const owner = (await run("doc.open", { path: at("locked2.pdf"), password: "another long one" })).id
    await run("annot.add", { doc: owner, annots: [{ page: 0, kind: "square", rect: [50, 50, 90, 90], color: "#dc2626" }] })
    await run("doc.save", { doc: owner })
    assert.match(check(at("locked2.pdf"), "--password=correct horse battery"), /AESv3/)
  })
  await test("certificate signature is valid, then notices tampering", async () => {
    const id = await run("sign.create_identity", { name: "Ada Example", path: at("ada.p12"), password: "certificate-pass" })
    const doc = await open("report.pdf")
    await run("sign.apply", { doc, identity: id.id, password: "certificate-pass", path: at("signed.pdf"), page: 0, rect: [320, 60, 540, 130], reason: "Approved" })
    check(at("signed.pdf"))
    const [s] = await run("sign.list", { doc })
    assert.equal(s.signer, "Ada Example")
    assert.notEqual(s.status, "invalid")
    assert.ok(s.covers_whole_file)
    const out = execFileSync("pdfsig", ["-nocert", at("signed.pdf")], { encoding: "utf8" })
    assert.match(out, /Signature is Valid/)
    const b = readFileSync(at("signed.pdf"))
    b[b.indexOf("/MediaBox") + 11] ^= 1
    writeFileSync(at("tampered.pdf"), b)
    const bad = (await run("doc.open", { path: at("tampered.pdf") })).id
    assert.equal((await run("sign.list", { doc: bad }))[0].status, "invalid")
  })
  await test("exports open in other programs", async () => {
    const doc = await open("report.pdf")
    const images = (await run("export.images", { doc, dir: tmp, name: "{name} {page}", format: "png", pages: [0, 1], dpi: 72 })).map((f) => f.replaceAll("\\", "/"))
    assert.equal(images.length, 2)
    assert.match(execFileSync("file", [images[0]], { encoding: "utf8" }), /PNG image data, 59\d x 84\d/)
    for (const format of ["docx", "txt", "html", "md", "rtf", "svg", "pdf_17", "pdf_image"]) {
      const [f] = await run("export.file", { doc, path: at(`out-${format}.${format.startsWith("pdf") ? "pdf" : format}`), format })
      if (format.startsWith("pdf")) check(f)
      if (format === "txt") assert.ok(readFileSync(f, "utf8").includes("Feiye is a small, fast reader"))
      if (format === "docx") assert.ok(execFileSync("unzip", ["-p", f, "word/document.xml"], { encoding: "utf8" }).includes("Section 1"))
    }
  })
  await test("exports ordinary PDFs: versions, pages, protection", async () => {
    const doc = await open("report.pdf")
    const info = (f, ...a) => execFileSync("pdfinfo", [...a, f], { encoding: "utf8" })
    const version = (f) => readFileSync(f, "latin1").slice(5, 8)
    const before = (await run("doc.state", { doc })).revision
    for (const v of ["1.4", "1.5", "2.0"]) {
      const [f] = await run("export.pdf", { doc, path: at(`v${v}.pdf`), version: v, pages: [1, 2] })
      check(f)
      assert.equal(version(f), v)
      assert.match(info(f), /Pages:\s+2\b/)
      if (v === "1.4") assert.ok(!readFileSync(f, "latin1").includes("/ObjStm"), "1.4 has no object streams")
    }
    await run("annot.add", { doc, annots: [{ page: 0, kind: "square", rect: [50, 50, 90, 90], color: "#dc2626" }] })
    const [f] = await run("export.pdf", { doc, path: at("shared.pdf"), flatten: true, sanitize: true, reduce: true, protect: { open_password: "correct horse battery", permissions: { print: "high", change: "any", copy: true, accessibility: true } } })
    assert.match(check(f, "--password=correct horse battery"), /AESv3/)
    assert.throws(() => info(f))
    assert.ok(!/Title:\s+\S/.test(info(f, "-upw", "correct horse battery")), "title removed")
    const copy = (await run("doc.open", { path: f, password: "correct horse battery" })).id
    assert.equal((await run("annot.list", { doc: copy })).length, 0)
    const after = await run("doc.state", { doc })
    assert.equal(after.revision, before + 1, "the open document only has its own edit")
    assert.equal(after.security, null)
  })
  await test("document timestamp from a timestamp authority", async () => {
    const ssl = (...a) => execFileSync("openssl", a, { cwd: tmp, stdio: "pipe" })
    writeFileSync(at("tsa.cnf"), `[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n[dn]\nCN=Test Timestamp Authority\n[ext]\nextendedKeyUsage=critical,timeStamping\n
[tsa]\ndefault_tsa=t\n[t]\nserial=./serial\ncrypto_device=builtin\nsigner_cert=./tsa.pem\nsigner_key=./tsa.key\nsigner_digest=sha256\ndefault_policy=1.2.3.4\ndigests=sha256\nordering=no\ntsa_name=no\ness_cert_id_chain=no\n`)
    writeFileSync(at("serial"), "01\n")
    ssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "tsa.key", "-out", "tsa.pem", "-days", "30", "-config", "tsa.cnf")
    const authority = createServer((q, r) => {
      const parts = []
      q.on("data", (d) => parts.push(d)).on("end", () => {
        writeFileSync(at("q.tsq"), Buffer.concat(parts))
        ssl("ts", "-reply", "-config", "tsa.cnf", "-section", "t", "-queryfile", "q.tsq", "-out", "r.tsr")
        r.writeHead(200, { "content-type": "application/timestamp-reply" }).end(readFileSync(at("r.tsr")))
      })
    })
    await new Promise((ok) => authority.listen(0, "127.0.0.1", ok))
    const doc = await open("report.pdf")
    await run("sign.timestamp", { doc, path: at("stamped.pdf"), url: `http://127.0.0.1:${authority.address().port}/` })
    authority.close()
    check(at("stamped.pdf"))
    const [s] = await run("sign.list", { doc })
    // Nobody vouches for this authority, so its time confirms nothing. The engine tests cover a trusted one.
    assert.equal(s.time_source, "claimed")
    assert.match(s.message, /timestamp authority is not known/)
    assert.equal(s.signer, "Test Timestamp Authority")
    assert.ok(s.covers_whole_file)
    assert.notEqual(s.status, "invalid")
  })
  await test("PDF/A is refused rather than faked when fonts are missing", async () => {
    const doc = await open("report.pdf")
    assert.equal(await refused("export.file", { doc, path: at("a.pdf"), format: "pdfa2b" }), "invalid")
  })
  await test("edits undo back to the original bytes", async () => {
    const doc = await open("report.pdf")
    await run("page.rotate", { doc, pages: [0], degrees: 90 })
    await run("page.delete", { doc, pages: [5] })
    await run("decor.watermark", { doc, text: "DRAFT" })
    assert.equal((await run("doc.state", { doc })).page_count, 5)
    for (let i = 0; i < 3; i++) await run("doc.undo", { doc })
    assert.ok(readFileSync(await saveAs(doc, "same.pdf")).equals(readFileSync(join(root, "tests/fixtures/report.pdf"))))
  })
  await test("comparison finds the edited page", async () => {
    const a = await open("report.pdf")
    copyFileSync(join(root, "tests/fixtures/report.pdf"), at("b.pdf"))
    const b = (await run("doc.open", { path: at("b.pdf") })).id
    await run("page.delete", { doc: b, pages: [2] })
    const r = await run("compare.run", { a, b, mode: "text" })
    assert.equal(r.summary.pages_removed, 1)
  })
} finally {
  server.kill()
  rmSync(tmp, { recursive: true, force: true })
}
console.log(failed ? `\n${failed} failed` : "\nall passed")
process.exit(failed ? 1 : 0)
