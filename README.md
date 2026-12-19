<p align="center">
  <img src="assets/images/SealCircle.png" width="128" alt="ArkamonBR" />
</p>

<h1 align="center">ArkamonBR Launcher</h1>

<p align="center">
  <strong>Launcher nativo de Minecraft em Rust + GPUI</strong><br />
  Rewrite completo do Helios Launcher — sem Electron, sem Node, sem navegador embutido.
</p>

<p align="center">
  <a href="https://github.com/PLNastalli/ArkamonBR/releases/latest"><img src="https://img.shields.io/github/v/release/PLNastalli/ArkamonBR?style=for-the-badge&logo=github&color=1f8c0b" alt="Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-2ea44f?style=for-the-badge" alt="Licença MIT" /></a>
  <img src="https://img.shields.io/badge/Rust-2024-000000?style=for-the-badge&logo=rust" alt="Rust 2024" />
  <img src="https://img.shields.io/badge/UI-GPUI%200.3-1f6feb?style=for-the-badge" alt="GPUI 0.3" />
  <img src="https://img.shields.io/badge/Plataforma-Windows%20x64-0078D6?style=for-the-badge&logo=windows" alt="Windows x64" />
</p>

<p align="center">
  <a href="#-funcionalidades">Funcionalidades</a> ·
  <a href="#-download">Download</a> ·
  <a href="#-compilando">Compilando</a> ·
  <a href="#-arquitetura">Arquitetura</a> ·
  <a href="#-como-o-launch-funciona">Launch</a> ·
  <a href="#-distribuição">Distribuição</a>
</p>

---

## 📸 Screenshots

| Landing | Notícias |
| :---: | :---: |
| ![Landing](docs/screenshots/landing.png) | ![Notícias](docs/screenshots/news.png) |
| **Login** | **Configurações · Java** |
| ![Login](docs/screenshots/login-options.png) | ![Java](docs/screenshots/settings-java.png) |
| **Primeira execução** | |
| ![Welcome](docs/screenshots/welcome.png) | |

## ✨ Funcionalidades

### Autenticação
- **Microsoft (OAuth 2.0)** — fluxo completo: authorize no navegador → código/redirect colado no launcher → Xbox Live → XSTS → token do Minecraft → perfil. Refresh automático de token (MS e MC) no login e na inicialização.
- **Offline** — contas locais com UUID vanilla (`OfflinePlayer:<nome>`), sem senha; validação de nick (3–16 caracteres).
- Múltiplas contas, troca rápida por overlay, logout individual e validação de sessão ao abrir.

### Launch
- **Forge** (1.12 e 1.13–1.20) e **Fabric** com mod lists (`--fml.modLists` / `--fabric.addMods`).
- Validação de integridade + download paralelo (até 8 workers, retry, `.part` atômico) de assets, bibliotecas, client jar, configs de log e módulos da distribuição.
- Extração de natives (pre-1.19 e 1.19+), classpath montado com override de libs do servidor sobre as do Mojang.
- Auto-connect (`--server`/`--port` ou `--quickPlayMultiplayer` em 1.20+), resolução/fullscreen, **processo detached** opcional com saída do jogo no log (`[Minecraft]`).

### Mods e Shaders
- Required / Optional mods com submods recursivos, toggles e persistência em `modConfigurations`.
- Drop-in mods (`jar`/`zip`/`litemod`, com `.disabled`) e shaderpacks (`optionsshaders.txt`).

### Java
- Descoberta automática (registry, PATH, `JAVA_HOME`, Program Files, runtimes do launcher/Minecraft).
- Validação via `java -XshowSettings:properties -version` (versão, vendor, 64-bit), seleção por range semver (`>=17.x`, `>=21.x`, `8.x`, …).
- Instalação automática de **Temurin/Corretto** (JRE/JDK) com verificação de hash.
- Sliders de RAM, executável customizável, argumentos JVM extras. Heap inicial `512M` com crescimento sob demanda até `-Xmx` (configs antigas são normalizadas).

### Interface (GPUI)
- Recriação fiel das telas do Helios: frame bar próprio (arrastar, duplo clique maximiza/restaura, minimizar, fechar), welcome, login, landing com avatar/skin, rail social, news (RSS, navegação e botão fechar), overlay de servidores/contas/diálogos, configurações (Account, Minecraft, Mods, Java, Launcher, About, Updates).
- Status de jogadores via Server List Ping, checagem de updates no GitHub Releases.
- Janela sem bordas nativa, F11 fullscreen, layout responsivo com tamanho mínimo 980×552.

### Distribuição
- 100% compatível com **`distribution.json`** do ecossistema Helios (servers, modules `Library`/`ForgeHosted`/`Forge`/`Fabric`/`Mods`/`VersionManifest`/`File`, `javaOptions`, `rss`, Discord).
- **Um único `.exe` autocontido**: fontes, imagens, ícones e traduções embutidos no binário (~26 MB). Sem console, sem instalador.

## 📥 Download

Baixe o executável mais recente em **[Releases](https://github.com/PLNastalli/ArkamonBR/releases/latest)** (`ArkamonBR.exe`) e execute.

- Windows 10/11 x64.
- Não requer instalação; criar atalho onde preferir.
- Dados: `%APPDATA%\ArkamonBR` (`config.json`, `distribution.json`, `launcher.log`).
- Arquivos de jogo (padrão): `%APPDATA%\ArkamonBR\data` (`common/`, `instances/`, `runtime/`).
- Instalações antigas do Helios Launcher são migradas automaticamente na primeira execução.

> O executável não é assinado; o SmartScreen pode pedir confirmação em "Mais informações → Executar assim mesmo".

## 🔨 Compilando

Requisitos: [Rust stable (toolchain MSVC)](https://rustup.rs), Visual Studio Build Tools (C++), Windows SDK.

```powershell
# clonar
git clone https://github.com/PLNastalli/ArkamonBR.git
cd ArkamonBR

# rodar em desenvolvimento (com console de logs)
cargo run -p helios-launcher

# build de release -> target\release\arkamonbr-launcher.exe
cargo build -p helios-launcher --release

# testes do core
cargo test -p helios-core
```

O `build.rs` do crate da UI varre `assets/` em tempo de compilação e embute tudo via `include_bytes!`; para distribuir, basta o `.exe` gerado.

## 🧱 Arquitetura

```
ArkamonBR/
├─ crates/
│  ├─ helios-core/          # motor do launcher, sem dependência de UI
│  │  ├─ config.rs          # config.json compatível com Helios + migração
│  │  ├─ distro.rs          # distribution.json, módulos, Maven, Java efetivo
│  │  ├─ auth.rs            # Microsoft OAuth/Xbox/XSTS/MC + contas offline
│  │  ├─ mojang.rs          # version manifest, assets, bibliotecas, status
│  │  ├─ download.rs        # validação por hash + downloader paralelo
│  │  ├─ java.rs            # descoberta/validação/instalação de JVMs
│  │  ├─ mods.rs            # configs de mods, drop-ins, shaderpacks
│  │  ├─ launch.rs          # ProcessBuilder (args JVM/jogo, classpath, natives)
│  │  ├─ news.rs            # parser RSS
│  │  └─ server_status.rs   # Server List Ping
│  └─ helios-launcher/      # app GPUI
│     ├─ app.rs             # estado, layout raiz, tema, tasks
│     ├─ views.rs           # welcome, login, landing, news, loading
│     ├─ settings.rs        # abas de configurações
│     ├─ overlay.rs         # diálogos, seleção de servidor/conta, login MS
│     ├─ input.rs           # TextInput com IME/seleção/clipboard
│     ├─ rich.rs            # renderizador HTML/Markdown → texto rico
│     ├─ winops.rs          # drag/maximize nativo no Windows (fix GPUI 0.3)
│     ├─ net.rs             # HttpClient do GPUI via reqwest
│     └─ assets.rs          # AssetSource com assets embutidos
├─ assets/                  # fontes, imagens, ícones, traduções (embutidos no exe)
└─ docs/screenshots/
```

| Camada | Responsabilidade |
| --- | --- |
| `helios-core` | Regras do launcher, rede, arquivos, Java, launch. Testável sem GUI (`cargo test -p helios-core`). |
| `helios-launcher` | Apenas apresentação e orquestração de tarefas assíncronas; toda operação bloqueante roda no executor de background do GPUI. |

## 🚀 Como o launch funciona

```
PLAY
 └─ valida JVM selecionada (ou faz system scan / instala Java)
     └─ refresh do distribution.json (fallback para cache local)
         └─ FullRepair: valida Mojang (4 estágios) + módulos da distro (MD5)
             └─ baixa somente o que falta (paralelo, com hash)
                 └─ carrega version.json e o manifesto do mod loader
                     └─ ProcessBuilder: classpath + natives + argumentos
                         └─ spawn (detached ou attached) + log [Minecraft]
```

## 📦 Distribuição

O launcher consome um `distribution.json` no formato Helios. Exemplo mínimo:

```json
{
  "version": "1.0.0",
  "rss": "https://exemplo.com/rss.xml",
  "servers": [
    {
      "id": "meu-servidor",
      "name": "Meu Servidor",
      "description": "Servidor principal",
      "icon": "https://exemplo.com/icon.png",
      "version": "1.0.0",
      "address": "play.exemplo.com:25565",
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

URL padrão (constante `REMOTE_DISTRO_URL` em `helios-core/src/distro.rs`), cache local em `%APPDATA%\ArkamonBR\distribution.json`; para desenvolvimento existe o modo `distribution_dev.json`.

Tipos de módulo suportados: `Library`, `ForgeHosted`, `Forge`, `Fabric`, `LiteLoader`, `ForgeMod`, `FabricMod`, `LiteMod`, `File`, `VersionManifest`.

## 🎨 Tema e personalização

- Textos/branding: `assets/lang/_custom.toml` (sobrescreve `en_US.toml` em tempo de compilação).
- Cores/fontes: `crates/helios-launcher/src/theme.rs`.
- Ícones da landing: URLs em `[ejs.landing]` do `_custom.toml`.
- Backgrounds: `assets/images/backgrounds/0..7.jpg` (um é sorteado a cada execução).

## 🗺️ Roadmap

- [x] Login Microsoft + Offline
- [x] Launch Forge 1.12–1.20 e Fabric
- [x] Auto-instalação de Java (Temurin/Corretto)
- [x] Drop-in mods e shaderpacks
- [x] Assets embutidos e build GUI sem console
- [ ] Assinatura de código do executável
- [ ] Suporte a Linux/macOS (depende do backend GPUI)
- [ ] Editor de instâncias múltiplas
- [ ] Discord Rich Presence nativo

## 🤝 Contribuindo

1. Abra uma issue descrevendo o bug/feature.
2. Fork → branch (`feat/minha-feature`) → commits claros.
3. `cargo test -p helios-core` e `cargo build -p helios-launcher --release` devem passar.
4. Pull request com print/descrição do antes e depois.

## 🙏 Créditos e Licença

- Código sob licença **MIT** — veja [LICENSE](LICENSE).
- Baseado no **[Helios Launcher](https://github.com/dscalzi/HeliosLauncher)** de Daniel Scalzi; o formato de distribuição, strings de localização e assets originais pertencem aos seus autores.
- UI construída com **[GPUI](https://gpui.rs)** (Zed Industries).

<p align="center"><sub>Feito com Rust, café e zero Electron.</sub></p>