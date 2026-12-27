# Contributing to ArkamonBR Launcher

Thanks for helping out! Issues and pull requests are welcome in English or Portuguese.

*Issues e pull requests em português são bem-vindos.*

## Reporting bugs and ideas

Open an [issue](https://github.com/PLNastalli/ArkamonBR/issues). For bugs, include:

- the launcher version and your Windows version;
- the steps to reproduce, and what you expected to happen;
- the relevant log lines or a screenshot.

Remove access tokens, email addresses and other personal data from logs before posting.
For larger changes, open an issue first so the approach can be agreed on.

## Setup

You need Windows x64, [Rust stable (MSVC)](https://rustup.rs), Visual Studio Build Tools (C++) and the Windows SDK.

```powershell
git clone https://github.com/PLNastalli/ArkamonBR.git
cd ArkamonBR
cargo run -p helios-launcher
```

## Where things live

- `crates/helios-core`: launcher rules, networking, files, Java and launching. No UI dependencies.
- `crates/helios-launcher`: the GPUI interface. Blocking work belongs on the background executor.
- `assets`: images, fonts, translations and the bundled `distribution.json`.

Put logic in `helios-core` where possible, so that it can be tested without a display.

## Checks

CI runs these on every pull request. Run them locally first:

```powershell
cargo test -p helios-core --locked
cargo build -p helios-launcher --locked
```

Add a test when you fix a bug or change behavior in `helios-core`.
The code is not fully `rustfmt`-formatted yet, so please don't reformat unrelated code.

## Pull requests

1. Fork the repository and create a branch, such as `feat/my-feature` or `fix/my-bug`.
2. Keep each pull request to one topic, with clear commit messages.
3. Explain what changed and why, and link the issue if there is one.
4. Add before/after screenshots for interface changes.

## Licensing

By contributing, you agree that your contribution is licensed under the [MIT License](LICENSE).
Only add code, fonts, images or mods that may be redistributed, and record their
source and license in [NOTICE](NOTICE).
