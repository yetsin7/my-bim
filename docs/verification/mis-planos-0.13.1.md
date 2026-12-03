# Mis Planos 0.13.1 verification — 2026-12-02

## Scope

Display-name migration; Create Similar (CS); plan flip controls; four-state
opening orientation; object double-click editing; fine window plans; macOS
Touch Bar/KVO crash mitigation. Rendering enhancements are deferred.

## Native crash regression

Local installed 0.13.0 crash reports at 09:47 and 10:45 had SIGABRT and
`_NSTouchBarFinderObservation invalidate` / KVO observer-removal frames.
The fix is upstream AccessKit #835 (see the vendored patch provenance).

- Published accesskit_macos 0.26.3, with upstream regression test:
  `observers_can_be_removed_after_dropping` **fails**: runtime class is reset
  to NSView while KVO still expects its observing subclass.
- Patched dependency: **8 / 8** main-thread integration tests pass, including
  removing observers after dropping and reattaching an adapter to an observed view.
- Native accessibility stays enabled; settings/recovery folder and bundle id are unchanged.

## Application validation

- `cargo fmt --all -- --check`: passed.
- `cargo clippy -p cc_app -p cc_engine -p cc_views --all-targets -- -D warnings`: passed.
- The first UI run exposed a collision between the new object context menu and
  the existing tag menu. The object menu now defers to annotation menus; the
  existing tag/bubble drag, rotate and hide regression covers this interaction.

- Final combined suite: 1,342 passed, one wall-clock assertion exceeded under
  concurrent compilation (`skp_definitions_that_fan_out_are_bounded`); two
  pre-existing ignored tests were skipped. Re-running the timing test with the
  release compiler temporarily paused passed in **3.826 s** (limit unchanged at
  10 s); the compiler resumed immediately afterward. All 1,343 tests therefore
  passed across the final suite and isolated recheck, not in one clean full run.
- Engine/view doctests passed (no doctests defined in those two crates).
- Release `ccad 0.13.1`: door and window orientation cycles survive saving and
  reopening after each change, visiting four states and returning to original
  parameters. A copied sample project was used; user projects were untouched.
- Release exports: floor plan, section, elevation and 3D PNGs plus a floor-plan
  PDF generated successfully. The four PNGs were inspected visually.

## Installed release

- Optimized release build completed successfully. The host toolchain emitted a
  `rust-objcopy` debug-info stripping warning because its libLLVM.dylib is missing;
  executable compilation/linking succeeded. `otool -L` confirms the installed
  app uses system frameworks/libraries and has no libLLVM runtime dependency.
- Installed `/Applications/Mis Planos.app`, version 0.13.1; ad-hoc code signature
  verified with `codesign --verify --deep --strict` before and after installation.
- The installed `ccad` repeated the save/reload orientation and five-export smoke
  test successfully. The GUI process started from the installed path and remains
  running. No new `mybim` native crash report appeared during this observation.
- Previous `/Applications/Mi Plano.app` (0.13.0) was unregistered and moved to the
  user's Trash. Only Mis Planos 0.13.1 remains installed in Applications. User
  documents, preferences and recovery data were not deleted.
- **Manual GUI verification is blocked:** computer-use reported the Mac's screen
  locked and could not unlock it. The user was asked to unlock it. Native window
  appearance, interactive installed-app workflows, and repeated normal quit/reopen
  cycles are NOT claimed as verified. Automated UI tests and upstream native KVO
  tests passed; these do not guarantee zero future crashes.


Installed executable SHA-256:

- `mybim`: `044dd28758544d592a33fa3f064dea288709ab0edc75997596fb5cbaf018c05c`
- `ccad`: `62b68002ee5b5d28a65ef494d0f4a952aa579d5bf25cfde1267caa459a990af8`
