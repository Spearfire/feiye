// Downloads the pinned PDFium build into vendor/. Usage: node scripts/fetch-pdfium.mjs [win-x64|linux-x64 ...]
import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

const BUILD = "8230"
const SHA256 = {
  "win-x64": "87e9e231c61305fb571cd18e2fa19f9d95a2f3604bd2214a82153da9bfaebdfa",
  "linux-x64": "c6574db9540041abed514ec5ab51a764a281b9c36bee764b81397ac39ead63a8",
}
const root = join(fileURLToPath(new URL("..", import.meta.url)), "vendor", "pdfium")
const targets = process.argv.length > 2 ? process.argv.slice(2) : [process.platform === "win32" ? "win-x64" : "linux-x64"]

for (const target of targets) {
  if (!SHA256[target]) throw new Error(`Unknown target ${target}. Choose from: ${Object.keys(SHA256).join(", ")}`)
  const dir = join(root, target)
  const version = join(dir, "VERSION")
  if (existsSync(version) && readFileSync(version, "utf8").includes(`BUILD=${BUILD}`)) {
    console.log(`PDFium ${BUILD} for ${target} is already here.`)
    continue
  }
  console.log(`Downloading PDFium ${BUILD} for ${target}`)
  const r = await fetch(`https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F${BUILD}/pdfium-${target}.tgz`)
  if (!r.ok) throw new Error(`Download failed: ${r.status} ${r.statusText}`)
  const data = Buffer.from(await r.arrayBuffer())
  const sum = createHash("sha256").update(data).digest("hex")
  if (sum !== SHA256[target]) throw new Error(`Checksum mismatch for ${target}. Expected ${SHA256[target]}, got ${sum}. Nothing was installed.`)
  rmSync(dir, { recursive: true, force: true })
  mkdirSync(dir, { recursive: true })
  writeFileSync(join(dir, "pdfium.tgz"), data)
  // A relative name keeps Windows drive letters away from tar. Windows 10 and later ship tar.
  const t = spawnSync("tar", ["-xzf", "pdfium.tgz"], { cwd: dir, stdio: "inherit" })
  if (t.status !== 0) throw new Error("tar could not unpack the download.")
  rmSync(join(dir, "pdfium.tgz"))
  console.log(`Installed in vendor/pdfium/${target}`)
}
