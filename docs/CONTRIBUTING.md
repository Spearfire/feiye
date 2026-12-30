# Working on Feiye

Read `docs/ARCHITECTURE.md` and `docs/COMMANDS.md` first, then the crate you are changing.

- `atlas_engine` (`WorkingDoc`, `Tx`, `structure`, `text`), `content_engine` (`Canvas`, `Font`, `append_to_page`) and
  `apollo_engine` (`RenderDoc`) are the foundation. Use their helpers rather than writing your own.
- Many real PDFs are slightly broken. Never `unwrap` on document data, never recurse without a depth limit,
  and treat every size and count in a file as hostile.
- References may be indirect anywhere: use `structure::get/dict/array/num/text`, not `Dictionary::get` directly, when reading.
- `/Annots`, `/Resources`, `/Kids` may be shared or inherited. Copy on write.
- Small modules with one job. No dead code, no TODOs left behind.
- Crates in `crates/` end in `_engine`. The ten listed in the About window have a name from mythology, `core`, `platform`, `content` and `app` are named after their job. The first line of each `lib.rs` says what it does.
  Other names carry no branding unless a person or a saved file sees them.
- Comments are for what is critical and cannot be seen in the code: a safety argument, a security rule, a crash to avoid.
  Never use one to defend the code or to say it cannot be improved.
- Tests live in `crates/<name>/tests/` and use `tests/fixtures/*.pdf`. Test behaviour that would hurt someone if it broke,
  and check results independently (reload the bytes, render them, run `qpdf --check` by hand).
