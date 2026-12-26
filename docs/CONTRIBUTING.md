# Working on Feiye

Read `docs/ARCHITECTURE.md` and `docs/COMMANDS.md` first, then the crate you are changing.

- `feiye-doc` (`WorkingDoc`, `Tx`, `structure`, `text`), `feiye-content` (`Canvas`, `Font`, `append_to_page`) and
  `feiye-render` (`RenderDoc`) are the foundation. Use their helpers rather than writing your own.
- Many real PDFs are slightly broken. Never `unwrap` on document data, never recurse without a depth limit,
  and treat every size and count in a file as hostile.
- References may be indirect anywhere: use `structure::get/dict/array/num/text`, not `Dictionary::get` directly, when reading.
- `/Annots`, `/Resources`, `/Kids` may be shared or inherited. Copy on write.
- Small modules with one job. Comments explain why, not what. No dead code, no TODOs left behind.
- Tests live in `crates/<name>/tests/` and use `tests/fixtures/*.pdf`. Test behaviour that would hurt someone if it broke,
  and check results independently (reload the bytes, render them, run `qpdf --check` by hand).
