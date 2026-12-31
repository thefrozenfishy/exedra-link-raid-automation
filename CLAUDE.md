# exedra-link-raid-automation

Rust workspace: `core/` (layout, regions, platform trait), `kernel/` (Autoplayer: link raid, crys
farming, daily chores; `kernel/src/regions.toml`), `crys/` (crys reader and reroller),
`shells/cli` (Windows egui app) and `shells/android` (Rust JNI + Kotlin APK).

## Commits (read CONTRIBUTING.md)

Commit titles are the release notes users see in the update banner, so keep that list short and
only about what matters to them:

- Before every commit, run `git log origin/main..main` to see what isn't pushed yet.
- A follow-up fix or tweak to a commit that isn't pushed yet is amended (or squashed) into that
  commit. Where that isn't possible, its title starts with `Internal:`.
- Only changes a user notices get `Feature:`, `Bugfix:` or `Change:`, with a plain one-line title
  for a player (under 80 characters). Tests, tooling, refactors and docs are `Internal:`.
- Work on `main` (no `dev` branch for small things). The owner pushes; don't push.

## Code

- When changing what text is read, change it for PC and Android alike (the kernel is shared; the
  shells only draw).
- New regions go in `kernel/src/regions.toml` (with `mobile_dy` / `ax` when the phone layout
  differs); update the region count in `kernel/tests/kernel.rs`.
- `cargo test --workspace` must pass. The Windows-only and Kotlin code can't be built here:
  read it twice.
- Never commit the Android signing keystore. `.github` is protected.
