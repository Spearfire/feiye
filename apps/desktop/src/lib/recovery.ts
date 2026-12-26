/** Keeps a copy of unsaved work, so a crash or power cut costs seconds instead of hours. */
import { ask, attempt, adopt, withPassword } from "./docs"
import { call } from "./host"
import { get } from "./store"
import type { DocState } from "./types"

const EVERY = 20_000
const written = new Map<number, number>()

export function keepCopies() {
  let busy = false
  setInterval(async () => {
    if (busy) return
    busy = true
    for (const { id, doc } of get().tabs) {
      if (!doc.dirty || written.get(id) === doc.revision) continue
      await call("recovery.write", { doc: id }).then(() => written.set(id, doc.revision), () => {})
    }
    busy = false
  }, EVERY)
}

export async function offerRecovery() {
  const left = await call<{ id: string; name: string }[]>("recovery.list").catch(() => [])
  if (!left.length) return
  const yes = await ask<boolean>((resolve) => ({ kind: "recover", names: left.map((l) => l.name), resolve }))
  if (yes) for (const { id, name } of left) await adopt(attempt(() => withPassword(name, (password) => call<DocState>("recovery.open", { id, password }))))
  else await call("recovery.drop", { ids: left.map((l) => l.id) }).catch(() => {})
}
