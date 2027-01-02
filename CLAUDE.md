# Working agreements for Claude

Blink is a public, open-source (GPL-3.0-or-later) screenshot tool for Windows, macOS and Linux, written in Rust.
Repository: `blink-screenshot/blink`. Website: `site/`, published to GitHub Pages. Read
`docs/DEVELOPMENT.md` for the architecture and the release process before larger changes.

## Commits and pull requests

- A `Co-Authored-By: Claude <noreply@anthropic.com>` trailer at the end of a commit message is fine. Do not add "Generated with Claude Code" lines or links to the Claude session to commits, pull requests or GitHub comments.
- Commit as `Blink <blink-screenshot@users.noreply.github.com>`: pass `-c user.name="Blink" -c user.email="blink-screenshot@users.noreply.github.com"` to `git commit`. Never commit with a personal name or email address.
- Never push to `main`. Work on a branch and open a pull request; the maintainer merges.
- If a pull request for the next version is already open, commit to its branch instead of starting a new branch and pull request, and update its title and description. Only start a separate branch when the maintainer asks for one.
- Commit messages and pull requests in English.
- The repository is public: never commit personal data, internal planning, pricing or strategy documents. Those belong outside the repository.

## Releasing

- A version is released by setting `version` in `Cargo.toml` and adding a `## [x.y.z] - date` section at the top of `CHANGELOG.md` (*New features*, *Improvements*, *Bug fixes*). Merging that to `main` publishes a **pre-release**; nobody gets it until the maintainer tests it and runs **Actions > Promote**. Never promote yourself, and never mark a release as latest in a workflow.
- Bump the version in every pull request that changes the app: new features `x.y+1.0`, only fixes or small improvements `x.y.z+1`. Changes to only the site, docs or CI need no version.
- `CHANGELOG.md` is what users read in the update window and in Settings > Updates > What's new: write for users, not developers, and say what they will notice.

## Code

- Run `cargo fmt` and `cargo test` before committing. Tests run on Windows, macOS and Linux. What talks to the system is in `src/platform/win/` and in `src/platform/desktop/` (macOS and Linux); `docs/PLATFORMS.md` says what works where. Screen recording is Windows-only.
- Every user-visible text goes through `t("...")`, with a translation in every table: `src/i18n_nl.rs`, `i18n_de.rs`, `i18n_fr.rs`, `i18n_es.rs`, `i18n_pt.rs` (Brazilian Portuguese) and `i18n_tr.rs`; a test fails if one is missing.
- Colours come from `src/theme.rs` only.
- After changing dependencies, run `python tools/third_party_notices.py`; CI fails if `THIRD-PARTY-NOTICES.md` is out of date.
- Keep claims on the website and in the README true: check them against the code (counts of backgrounds, devices, emoji, capture modes, what works on which system) when features change.
