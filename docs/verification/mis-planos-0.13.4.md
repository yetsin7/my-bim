# Mis Planos 0.13.4 verification

- `cargo fmt --all` and `git diff --check` passed.
- `cargo nextest run --workspace --locked`: 2,824 tests passed and 13 were skipped.
- `cargo test --workspace --doc --locked`: 3 doctests passed.
- `cargo clippy --locked -p cc_core -p cc_views -p cc_engine -p cc_app --all-targets -- -D warnings` passed.
- Clash regression cases cover different base levels and permanent category
  visibility. The takeoff case combines view visibility and level filters and
  checks the material-by-category counts.
- A synthetic project with 1,000 walls produced the expected 500 clashes.
  Material totals counted 1,000 walls in the wall category.
- The sheet duplication regression checks unique numbering, independent
  viewport copies, dimensions and callouts, section marks routed to the
  correct sheet, and undo/redo as one transaction.
- The combined PDF was opened with Poppler. It contained A3 landscape and
  A2 portrait pages whose rendered pixels matched their individual exports.
- The wall placement regression covers a structural override, an arc mode,
  a top constraint shifted to the next storey, and the effective-height
  fallback where that storey has no corresponding top level.
- Built the optimized ARM64 app and verified the DMG checksum and the installed
  bundle's signature. Opened `Casa simples` in the installed app, verified
  version 0.13.4 in About, and checked the Spanish controls for both review
  reports and the combined PDF command. The preceding 0.13.3 bundle is archived
  in `target/dist/Mis-Planos-0.13.3-respaldo.zip`.
