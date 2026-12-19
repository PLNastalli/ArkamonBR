# ArkamonBR Launcher

Native Rust + GPUI rewrite of [Helios Launcher](https://github.com/dscalzi/HeliosLauncher) (rebranded as **ArkamonBR**).

No Electron, no Node, no embedded browser: the UI is drawn directly with Zed's `gpui` GPU framework and all launcher logic (auth, distribution index, downloads, Java management, Forge/Fabric launching) lives in a plain Rust core crate.

## Workspace

- `crates/helios-core` — launcher engine (no UI dependencies):
  - `config.rs` — Helios-compatible `config.json` (settings, accounts, mod configs, Java configs, news cache) with automatic migration from Helios Launcher / older ArkamonBR paths.
  - `distro.rs` — `distribution.json` API, Helios server/module model, Maven path resolution, effective Java options.
  - `auth.rs` — Microsoft OAuth (device auth-code flow with browser paste, Xbox Live/XSTS/Minecraft services, refresh), legacy auth endpoints kept for reference, and **offline accounts** (vanilla `OfflinePlayer:<name>` UUIDs).
  - `mojang.rs`, `download.rs` — Mojang version manifest/asset/library validation + parallel resilient downloader with progress.
  - `java.rs` — JVM discovery (registry, PATH, Program Files, launcher runtimes), `-XshowSettings` parsing, semver range matching, Temurin/Corretto auto-install.
  - `mods.rs` — mod configuration sync/toggling, drop-in mods, shaderpacks.
  - `launch.rs` — ProcessBuilder port (1.12– and 1.13+ JVM/game args, classpath, natives extraction, Forge/Fabric mod lists, auto-connect, detached spawn, `[Minecraft]` log piping).
  - `news.rs`, `server_status.rs` — RSS news + Minecraft server list ping.
- `crates/helios-launcher` — GPUI application:
  - Pixel-faithful recreation of the Helios views: custom frameless frame bar (drag / double-click maximize / minimize / close), welcome, login options (Microsoft + Offline), offline login, landing (avatar & skin, media rail, news panel, server status, launch progress), overlay dialogs (alerts, server select, account select, Microsoft login), settings (Account, Minecraft, Mods, Java, Launcher, About, Updates).
  - Custom text input widget with IME/selection/clipboard support, markdown/HTML rich text renderer, native window operations fixed for GPUI 0.3 on Windows (drag + maximize toggle).

## Build & run

```powershell
# Debug run
cargo run -p helios-launcher

# Release build (recommended)
cargo build -p helios-launcher --release
.\target\release\arkamonbr-launcher.exe
```

Run from the repository root (or keep `assets/` next to the executable); asset lookup checks the manifest dir, CWD and executable-relative paths.

Tests:

```powershell
cargo test -p helios-core
```

## Data locations

- Launcher data: `%APPDATA%\ArkamonBR` (`config.json`, `distribution.json`, `launcher.log`)
- Game data (default): `%APPDATA%\ArkamonBR\data` (`common/`, `instances/`, `runtime/`)

Existing Helios Launcher installs are migrated automatically on first start (config, cached distribution and the old `.helioslauncher` game data folder).

## Notes

- Architecture defaults to a `512M` initial heap with the user-configured maximum (`-Xmx`), and older configs that had `-Xms == -Xmx` are normalized on load so the JVM does not pre-commit the whole heap.
- Forge 1.19.4 / Fabric 1.20.4 demo distributions from the stock Helios distribution index launch end-to-end.
- The Microsoft login uses the Helios Azure client id: the browser opens the authorize page and the redirect URL (or just the code) is pasted back into the launcher, which then completes the Xbox → XSTS → Minecraft chain.
- Mojang legacy login/account UI is intentionally hidden — Mojang accounts no longer exist; Microsoft and Offline login are offered instead.
