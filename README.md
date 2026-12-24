<p align="center">
  <img src="assets/images/ArkamonLogo.png" width="160" alt="ArkamonBR" />
</p>

<h1 align="center">ArkamonBR Launcher</h1>

<p align="center">
  <strong>Native Minecraft launcher built with Rust + GPUI</strong><br />
  A complete rewrite of Helios Launcher — no Electron, no Node, no embedded browser.
</p>

<p align="center">
  <a href="https://github.com/PLNastalli/ArkamonBR/releases/latest"><img src="https://img.shields.io/github/v/release/PLNastalli/ArkamonBR?style=for-the-badge&logo=github&color=1f8c0b" alt="Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-2ea44f?style=for-the-badge" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/Rust-2024-000000?style=for-the-badge&logo=rust" alt="Rust 2024" />
  <img src="https://img.shields.io/badge/UI-GPUI%200.3-1f6feb?style=for-the-badge" alt="GPUI 0.3" />
  <img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D6?style=for-the-badge&logo=windows" alt="Windows x64" />
</p>

<p align="center">
  <a href="#-features">Features</a> ·
  <a href="#-download">Download</a> ·
  <a href="#-building">Building</a> ·
  <a href="#-architecture">Architecture</a> ·
  <a href="#-how-launching-works">Launch</a> ·
  <a href="#-distribution">Distribution</a>
</p>

---

## 📸 Screenshots

| Landing | News |
| :---: | :---: |
| ![Landing](docs/screenshots/landing.png) | ![News](docs/screenshots/news.png) |
| **Login** | **Settings · Java** |
| ![Login](docs/screenshots/login-options.png) | ![Java](docs/screenshots/settings-java.png) |
| **First run** | **Instances** |
| ![Welcome](docs/screenshots/welcome.png) | ![Instances](docs/screenshots/instances.png) |

## ✨ Features

### Authentication
- **Microsoft (OAuth 2.0)** — automatic browser login: opens the default browser and receives the authorization code on a local loopback redirect (`http://127.0.0.1:<port>/`, no copy/paste) → Xbox Live → XSTS → Minecraft token → profile. Automatic MS/MC token refresh on startup and on demand.
- **Offline** — local accounts with vanilla UUIDs (`OfflinePlayer:<name>`), no password; username validation (3–16 chars).
- Multiple accounts, quick switch overlay, per-account logout and session validation on startup.
- **Discord Rich Presence** — native IPC client (no SDK): shows the server, account, large/small artwork while the game is running and clears automatically when it exits.

### Launching
- **Forge** (1.12 and 1.13–1.20) and **Fabric** mod lists (`--fml.modLists` / `--fabric.addMods`).
- Integrity validation + parallel downloader (up to 8 workers, retries, atomic `.part` files) for assets, libraries, client jar, log configs and distribution modules.
- Native extraction (pre-1.19 and 1.19+), classpath assembly with server libraries overriding Mojang's.
- Auto-connect (`--server`/`--port`, or `--quickPlayMultiplayer` on 1.20+), resolution/fullscreen, optional **detached process** with game output piped to the launcher log (`[Minecraft]`).

### Mods & Shaders
- Required / Optional mods with recursive sub-modules, toggles and persistence in `modConfigurations`.
- Drop-in mods (`jar`/`zip`/`litemod`, `.disabled` support) and shaderpacks (`optionsshaders.txt`).
- **Graphics mode (LIGHT / COMPLETE)**: persisted as `graphicsMode` (`leve` / `completo`, default `completo`) in `config.json` and toggled from the landing page card. LIGHT resolves only the required modules and skips optional modules during validation/download; COMPLETE launches every mod (optional toggles in Settings -> Mods stay available, locked while LIGHT is active).

### Java
- Automatic discovery (Windows registry, PATH, `JAVA_HOME`, Program Files, launcher/Minecraft runtimes).
- Validation through `java -XshowSettings:properties -version` (version, vendor, 64-bit), semver range matching (`>=17.x`, `>=21.x`, `8.x`, …).
- Automatic **Temurin/Corretto** installation with hash verification.
- RAM sliders, custom executable, extra JVM arguments. Initial heap of `512M` growing up to `-Xmx` on demand (older configs are normalized on load). `-Xmx` is capped to 60% of physical RAM, `_JAVA_OPTIONS` / `JAVA_TOOL_OPTIONS` / `JDK_JAVA_OPTIONS` are stripped from the game process, and a JVM preflight runs the planned VM arguments with `-version` before launching so startup failures show the real error instead of javaw's dialog. Before launch the instance `options.txt` is normalized so `preferredGraphicsBackend` stays `default` (the game's automatic graphics backend with OpenGL fallback) - Vulkan is never left as the preferred backend on machines without it (Voxy only runs on OpenGL).

### Interface (GPUI)
- Faithful recreation of Helios' screens: custom frame bar (drag, double-click maximize/restore, minimize, close), welcome, login, landing with avatar/skin, social rail, news panel (RSS, pagination, close button), overlays for server/account selection and dialogs, settings (Account, Minecraft, Mods, Java, Launcher, About, Updates).
- Server player count via Server List Ping and update checks against GitHub Releases.
- **Instances tab** in Settings: per-server disk usage, world/mod/screenshot counts, open folder and delete data (with confirmation).
- Native borderless window, F11 fullscreen, responsive layout with 980×552 minimum size.

### Distribution
- Fully compatible with the Helios **`distribution.json`** format (servers, modules `Library`/`ForgeHosted`/`Forge`/`Fabric`/`Mods`/`VersionManifest`/`File`, `javaOptions`, `rss`, Discord).
- **Bundled server - ArkamonBR Lobby (Minecraft 1.21.1)**: the executable ships its own `assets/distribution.json` fallback and pulls the current one from the repository on every start/launch (`raw.githubusercontent.com/PLNastalli/ArkamonBR/main/assets/distribution.json`, cached at `%APPDATA%\ArkamonBR\distribution.json`, requested with `Cache-Control: no-cache`). It launches vanilla **1.21.1 + Fabric 0.20.1** (Java 21) with the 69 mods of the ArkamonBR Lobby 1.21.1 pack as **FabricMod modules downloaded on demand** - **44 required** (essential client mods incl. Custom Name nametags and Easy Mob Spawn Control, locked in Settings -> Mods) and **25 optional** (visual/QoL extras such as Voxy, Punchy, animation mods, Emotecraft, Xaero's Minimap, REI, Better End/Nether) - plus the 111 client config files. A **Graphics** selector on the landing page switches between **LIGHT** (only the required mods: optional modules are neither downloaded nor loaded) and **COMPLETE** (all mods, the full experience). Mods and configs are served from this repository's GitHub releases (`mods-1.21.1`, `config-1.21.1`, prereleases so they never shadow `releases/latest`). The 26.4.1 RenderPearl/Java 25 special cases (OpenGL backend + `mipmapLevels:0` normalization and `-XX:+UseCompactObjectHeaders`) stay version-gated to 26.4.1 servers.
- **Single instance & RUNNING state**: opening `ArkamonBR.exe` again focuses the existing window instead of starting a second launcher. After PLAY the launcher switches to ⟳ RUNNING (pid tracked in `instances/<server>/arkamonbr-game.pid`, restored if the launcher is reopened) and blocks launching another game; PLAY returns when the game exits.
- **Auto-update**: on startup the launcher checks GitHub Releases (`PLNastalli/ArkamonBR`); when a newer version exists it downloads the new `ArkamonBR.exe` (sha256 verified), swaps itself and restarts automatically. Mods/configs update without a new exe because the distribution is pulled from the repo and file validation re-downloads whatever MD5 changed.
- **Single self-contained `.exe`**: fonts, images, icons and translations are embedded into the binary (~27 MB). No console window, no installer.

## 📥 Download

Grab the latest executable from **[Releases](https://github.com/PLNastalli/ArkamonBR/releases/latest)** (`ArkamonBR.exe`) and run it.

- Windows 10/11 x64.
- No installation required; create a shortcut wherever you like.
- Data: `%APPDATA%\ArkamonBR` (`config.json`, `distribution.json`, `launcher.log`).
- Game files (default): `%APPDATA%\ArkamonBR\data` (`common/`, `instances/`, `runtime/`).
- Existing Helios Launcher installs are migrated automatically on first start.

> The executable is not code-signed; Windows SmartScreen may ask for confirmation under "More info → Run anyway".

## 🔨 Building

Requirements: [Rust stable (MSVC toolchain)](https://rustup.rs), Visual Studio Build Tools (C++), Windows SDK.

```powershell
# clone
git clone https://github.com/PLNastalli/ArkamonBR.git
cd ArkamonBR

# run in development (console logs enabled)
cargo run -p helios-launcher

# release build -> target\release\arkamonbr-launcher.exe
cargo build -p helios-launcher --release

# core tests
cargo test -p helios-core
```

The UI crate's `build.rs` scans `assets/` at compile time and embeds everything with `include_bytes!`; the generated `.exe` is all you need to distribute.

### Code signing

```powershell
# self-signed certificate (CN=ArkamonBR, created in CurrentUser\My on first run)
powershell -ExecutionPolicy Bypass -File scripts\sign.ps1

# release build with a real certificate (PFX)
$env:SIGN_PFX = 'C:\certs\arkamonbr.pfx'
$env:SIGN_PFX_PASSWORD = 'secret'
powershell -ExecutionPolicy Bypass -File scripts\sign.ps1 -Path ArkamonBR.exe
```

Signing uses `signtool.exe` from the Windows SDK (SHA-256 + DigiCert RFC 3161 timestamp). A self-signed certificate produces a cryptographically valid Authenticode signature, but Windows SmartScreen will only trust binaries signed with a publicly trusted (OV/EV) certificate.

## 🧱 Architecture

```
ArkamonBR/
├─ crates/
│  ├─ helios-core/          # launcher engine, no UI dependencies
│  │  ├─ config.rs          # Helios-compatible config.json + migration
│  │  ├─ distro.rs          # distribution.json, modules, Maven, effective Java
│  │  ├─ auth.rs            # Microsoft OAuth/Xbox/XSTS/MC + offline accounts
│  │  ├─ mojang.rs          # version manifest, assets, libraries, status
│  │  ├─ download.rs        # hash validation + parallel downloader
│  │  ├─ java.rs            # JVM discovery/validation/installation
│  │  ├─ mods.rs            # mod configs, drop-ins, shaderpacks
│  │  ├─ launch.rs          # ProcessBuilder (JVM/game args, classpath, natives)
│  │  ├─ news.rs            # RSS parser
│  │  ├─ discord.rs         # native Discord IPC Rich Presence client
│  │  ├─ instances.rs       # per-server instance stats + cleanup
│  │  └─ server_status.rs   # Server List Ping
│  └─ helios-launcher/      # GPUI app
│     ├─ app.rs             # state, root layout, theme, tasks
│     ├─ views.rs           # welcome, login, landing, news, loading
│     ├─ settings.rs        # settings tabs
│     ├─ overlay.rs         # dialogs, server/account select, MS login
│     ├─ input.rs           # TextInput with IME/selection/clipboard
│     ├─ rich.rs            # HTML/Markdown → rich text renderer
│     ├─ winops.rs          # native drag/maximize on Windows (GPUI 0.3 fixes)
│     ├─ net.rs             # GPUI HttpClient backed by reqwest
│     └─ assets.rs          # AssetSource with embedded assets
├─ assets/                  # fonts, images, icons, translations (embedded in exe)
├─ scripts/sign.ps1         # Authenticode code signing (signtool)
└─ docs/screenshots/
```

| Layer | Responsibility |
| --- | --- |
| `helios-core` | Launcher rules, networking, files, Java, launching. Testable without a display (`cargo test -p helios-core`). |
| `helios-launcher` | Presentation and async task orchestration only; every blocking operation runs on GPUI's background executor. |

## 🚀 How launching works

```
PLAY
 └─ validates selected JVM (or runs system scan / installs Java)
     └─ loads bundled distribution.json (local, synced at startup)
         └─ FullRepair: validates Mojang index (4 stages) + distro modules (MD5)
             └─ downloads only what's missing (parallel, hash checked)
                 └─ loads version.json and the mod loader manifest
                     └─ ProcessBuilder: classpath + natives + arguments
                         └─ spawns (detached or attached) + pipes [Minecraft] logs
```

## 📦 Distribution

The launcher consumes a `distribution.json` in the Helios format. Minimal example:

```json
{
  "version": "1.0.0",
  "rss": "https://example.com/rss.xml",
  "servers": [
    {
      "id": "my-server",
      "name": "My Server",
      "description": "Main server",
      "icon": "https://example.com/icon.png",
      "version": "1.0.0",
      "address": "play.example.com:25565",
      "minecraftVersion": "1.19.4",
      "mainServer": true,
      "autoconnect": true,
      "javaOptions": { "supported": ">=17.x", "suggestedMajor": 17 },
      "modules": [
        {
          "id": "net.minecraftforge:forge:1.19.4-45.0.9:universal",
          "name": "Forge",
          "type": "ForgeHosted",
          "artifact": { "size": 0, "MD5": "", "url": "https://..." }
        }
      ]
    }
  ]
}
```

The release launcher ships a bundled `assets/distribution.json` containing the **ArkamonBR Lobby (Minecraft 1.21.1)** server: vanilla 1.21.1 + Fabric 0.20.1 (`net.fabricmc:fabric-loader:0.20.1` with the loader profile from `meta.fabricmc.net` as `VersionManifest` and the ASM / sponge-mixin / intermediary libraries), the 69 mods as top-level `FabricMod` modules (44 `required` essential mods plus 25 optional with `def: true` incl. Custom Name required and Voxy optional, jars downloaded into `common/mods/fabric/...` and passed with `--fabric.addMods @forgeMods.list`) and 111 `File` modules for the client `config/` folder (downloaded into the instance directory). `graphicsMode: leve` skips every optional module in validation, download and launch; `completo` uses them all. On startup `main.rs` seeds the bundled copy to `%APPDATA%\ArkamonBR\distribution.json` when there is no cache and lets `DistributionApi` pull the current distribution from the repository (falling back to the local cache if offline); stale drop-in jars that duplicate a managed module are pruned automatically. The Updates tab checks this repository's releases; a newer release triggers the self-update (download -> rename running exe to `.old` -> swap -> restart).

Supported module types: `Library`, `ForgeHosted`, `Forge`, `Fabric`, `LiteLoader`, `ForgeMod`, `FabricMod`, `LiteMod`, `File`, `VersionManifest`.

## 🎨 Theme & customization

- Strings/branding: `assets/lang/_custom.toml` (overrides `en_US.toml` at compile time).
- Colors/fonts: `crates/helios-launcher/src/theme.rs`.
- Landing icons: URLs under `[ejs.landing]` in `_custom.toml`.
- The launcher embeds the Arca spawn photo from `assets/images/backgrounds/arca.jpg`. Replace it and rebuild to change the background.

## 🗺️ Roadmap

- [x] Microsoft + Offline login
- [x] Forge 1.12–1.20 and Fabric launching
- [x] Automatic Java provisioning (Temurin/Corretto)
- [x] Drop-in mods and shaderpacks
- [x] Embedded assets and console-less GUI build
- [x] Native Discord Rich Presence (built-in IPC client over the local pipe, no Discord SDK)
- [x] Instance manager (Settings → Instances: disk usage, worlds/mods/screenshots, open folder, delete data)
- [x] Code signing pipeline (`scripts/sign.ps1`: Authenticode SHA-256 via signtool — self-signed or PFX certificate)
- [ ] Linux/macOS builds — Windows-only code is cfg-gated and the GPUI platform layer exposes X11/Wayland and macOS, but no Linux/macOS build has been validated yet

## 🤝 Contributing

1. Open an issue describing the bug/feature.
2. Fork → branch (`feat/my-feature`) → clear commits.
3. `cargo test -p helios-core` and `cargo build -p helios-launcher --release` must pass.
4. Pull request with before/after screenshots or descriptions.

## 🙏 Credits & License

- Source code under the **MIT** license — see [LICENSE](LICENSE).
- Based on **[Helios Launcher](https://github.com/dscalzi/HeliosLauncher)** by Daniel Scalzi; the distribution format, localization strings and original art assets belong to their respective authors.
- UI built with **[GPUI](https://gpui.rs)** (Zed Industries).

<p align="center"><sub>Built with Rust, coffee and zero Electron.</sub></p>