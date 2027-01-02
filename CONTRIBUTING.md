# Contributing to Blink

Thanks for wanting to help. Bug reports, ideas and pull requests are all welcome.

## Reporting a bug

Open an [issue](https://github.com/blink-screenshot/blink/issues/new/choose) and include:

- your Blink version (Settings > About) and your system: the Windows or macOS version, or the Linux distribution, desktop and whether it is X11 or Wayland
- your monitor setup if it is about capturing (number of monitors, scaling per monitor)
- what you did, what you expected, and what happened instead; a screenshot helps

Security problems: please do not open a public issue, see [SECURITY.md](SECURITY.md).

## Suggesting a feature

Open an issue describing the problem you want to solve before writing code. Blink tries to stay small and focused on capture, annotate, redact and present; features that pull in a lot of new UI or dependencies need a good reason.

## Building

You need a stable Rust toolchain ([rustup](https://rustup.rs)).

```
cargo test
cargo run --release              # the full app in the tray
cargo run --release -- --open some-image.png   # the editor only
```

This works on Windows, macOS and Linux. Screen recording is Windows only; [docs/PLATFORMS.md](docs/PLATFORMS.md) lists what each system can do. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) explains the architecture, the packages and the release process.

## Pull requests

- Keep a pull request to one change. Smaller is easier to review.
- Run `cargo fmt` and `cargo test` before pushing. CI runs the tests on Windows, macOS and Linux.
- Every user-visible text goes through `t("...")`; add its translation to every table in `src/i18n_*.rs` (Dutch, German, French, Spanish, Portuguese, Turkish; a test fails when one is missing). If you do not speak one of them, say so in the pull request and a maintainer will add it.
- If you change dependencies, run `python tools/third_party_notices.py`.
- Describe user-visible changes in your pull request; the maintainer adds them to `CHANGELOG.md` at release time.
- Colours come from `src/theme.rs`; do not hard-code new ones.

By submitting a pull request you agree that your contribution is licensed under the [GPL-3.0-or-later](LICENSE), like the rest of Blink.

## Code of conduct

Be kind and assume good intent. See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
