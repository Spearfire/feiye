// Turns on automatic updates for your GitHub repository.
// Usage: node scripts/setup-updates.mjs OWNER/REPO
import { spawnSync } from "node:child_process"
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs"
import { homedir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

const repo = process.argv[2]
if (!/^[\w.-]+\/[\w.-]+$/.test(repo ?? "")) {
  console.error("Usage: node scripts/setup-updates.mjs OWNER/REPO")
  process.exit(1)
}
const app = join(fileURLToPath(new URL("..", import.meta.url)), "apps", "desktop")
// Outside the repository on purpose: whoever holds this key can ship updates to your users.
const keys = join(homedir(), ".feiye")
const key = join(keys, "updater.key")
mkdirSync(keys, { recursive: true })
if (existsSync(key)) console.log(`Using the key that is already at ${key}`)
else {
  console.log("Choose a password for the signing key, or press Enter twice for none.\n")
  const cli = join(app, "node_modules", "@tauri-apps", "cli", "tauri.js")
  if (!existsSync(cli)) throw new Error("Run `npm install` in apps/desktop first.")
  const r = spawnSync(process.execPath, [cli, "signer", "generate", "-w", key], { stdio: "inherit" })
  if (r.status !== 0) process.exit(r.status ?? 1)
}
const path = join(app, "src-tauri", "tauri.conf.json")
const conf = JSON.parse(readFileSync(path, "utf8"))
conf.bundle.createUpdaterArtifacts = true
conf.plugins.updater.pubkey = readFileSync(`${key}.pub`, "utf8").trim()
conf.plugins.updater.endpoints = [`https://raw.githubusercontent.com/${repo}/updates/latest.json`]
writeFileSync(path, `${JSON.stringify(conf, null, 2)}\n`)
console.log(`
Updates now come from the branch "updates" of https://github.com/${repo}

1. On GitHub, open Settings > Secrets and variables > Actions and add:
     TAURI_SIGNING_PRIVATE_KEY           the whole content of ${key}
     TAURI_SIGNING_PRIVATE_KEY_PASSWORD  the password you chose (skip if none)
2. Back up ${key} somewhere safe. If it is lost, installed copies can never update again.
3. Commit the changed tauri.conf.json. It holds only the public key.
`)
