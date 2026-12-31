# Contributing

## Commit messages are release notes

Both apps show users the titles of the last three changes they're missing (the update banner,
`shells/cli/src/update.rs` and `MainActivity.kt`). So the first line of every commit that touches
the code (`core/`, `kernel/`, `crys/`, `shells/`) is written for a player, not a developer:

- Start with what kind of change it is:
  - `Feature:` something new you can do.
  - `Bugfix:` something that went wrong and now doesn't.
  - `Change:` something that works differently now.
  - `Internal:` tests, tooling, refactors, docs: nothing a user would notice. The banner leaves
    these out.
- Then say what the user notices, in plain words, ideally with the screen or tool it's about:
  - Good: `Bugfix: hosting no longer steps the level down to 1 and back up when it can't read it`
  - Not: `Host level: fall back to the Lvl. label when host_difficulty reads empty`
- Keep it to one line, about 80 characters at most. Region names, OCR scores and other technical
  detail go in the description (the lines after a blank line), which the banner doesn't show.
- One change per commit where you can. A follow-up fix or tweak to something not yet pushed
  belongs in that commit (amend or squash), not in a second one the banner would list. Where
  that isn't possible, give the follow-up an `Internal:` title, so the list users see stays short
  and only shows changes that matter to them.

Merge commits are never shown, and neither are commits outside the code folders (boss schedule,
community list, docs).
