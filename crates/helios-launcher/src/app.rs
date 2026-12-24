use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    App, AppContext, Context, Entity, IntoElement, Subscription, Window, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, relative,
};
use helios_core::config::{Config, GraphicsMode, gb_to_ram_label, ram_to_gb};
use helios_core::distro::{DistributionApi, HeliosDistribution, HeliosServer};
use helios_core::java;
use helios_core::lang;
use helios_core::launch::{self, LaunchInputs};
use helios_core::mods::{self, DropinMod, ModUiEntry, Shaderpack};
use helios_core::mojang::{self, MojangStatus};
use helios_core::news::{self, NewsArticle};
use helios_core::paths;
use helios_core::server_status::get_server_status;
use helios_core::util::{self, HashAlgo, LAUNCHER_VERSION};

use crate::input::TextInput;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Welcome,
    LoginOptions,
    LoginMojang,
    LoginOffline,
    Landing,
    Settings,
    Waiting,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsTab {
    Account,
    Minecraft,
    Mods,
    Java,
    Launcher,
    Instances,
    About,
    Updates,
}

#[derive(Clone)]
pub enum OverlayCmd {
    None,
    Close,
    Quit,
    LaunchFailureOk,
    InstallJava { major: u32, distribution: Option<String>, supported: String, launch_after: bool },
    JavaUnderstood,
    JavaGoBack { major: u32, supported: String, launch_after: bool },
    JavaRescan { launch_after: bool },
    OpenLoginOptions,
    SelectAnotherAccount,
    ConfirmLogout { uuid: String, is_last: bool },
    OpenUrl(String),
    MsCancel,
    DeleteInstance { server_id: String },
}

#[derive(Clone)]
pub enum Overlay {
    Alert {
        title: String,
        desc: String,
        ack_label: String,
        dismiss_label: Option<String>,
        ack: OverlayCmd,
        dismiss: OverlayCmd,
    },
    ServerSelect {
        selected: String,
    },
    AccountSelect {
        selected: String,
        after_select: AccountAfterSelect,
    },
    MsLogin {
        status: String,
        error: Option<String>,
        busy: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AccountAfterSelect {
    Validate,
    GoLanding,
}

pub enum NewsState {
    Idle,
    Loading,
    Failed,
    None,
    Ready(Vec<NewsArticle>),
}

pub enum LaunchState {
    Idle,
    Busy { percent: u32, detail: String },
    /// Game process is running (launched by this or an earlier launcher session).
    Running { pid: u32 },
}

#[derive(Clone)]
pub enum UpdateStatus {
    Idle,
    Checking,
    Updating { version: String },
    UpToDate { version: String, release: Option<GithubRelease> },
    Available { release: GithubRelease, prerelease: bool },
    Error(String),
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct GithubRelease {
    #[serde(rename = "tag_name", default)]
    pub tag: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: String,
}

pub struct ModsUi {
    pub req: Vec<ModUiEntry>,
    pub opt: Vec<ModUiEntry>,
    pub dropin: Vec<DropinMod>,
    pub shaders: Vec<Shaderpack>,
    pub shader_selected: String,
    pub shader_dropdown_open: bool,
    pub loaded_server: String,
}

impl Default for ModsUi {
    fn default() -> Self {
        ModsUi {
            req: Vec::new(),
            opt: Vec::new(),
            dropin: Vec::new(),
            shaders: Vec::new(),
            shader_selected: "OFF".into(),
            shader_dropdown_open: false,
            loaded_server: String::new(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct RamDrag {
    pub is_max: bool,
    pub start_val: f64,
    pub start_x: f32,
}

pub struct SettingsUi {
    pub width_invalid: bool,
    pub height_invalid: bool,
    pub jvm_invalid: bool,
    pub exec_details_ok: Option<bool>,
    pub exec_details_text: String,
    pub mods: ModsUi,
    pub ram_drag: Option<RamDrag>,
    pub logs_open: bool,
    pub logs_text: String,
    pub update: UpdateStatus,
    pub releases: Vec<GithubRelease>,
    pub release_notes_loaded: bool,
    pub instances: Vec<helios_core::instances::InstanceInfo>,
    pub instances_loading: bool,
    pub instances_loaded: bool,
}

pub struct LauncherApp {
    pub launcher_dir: PathBuf,
    pub config: Config,
    pub first_launch: bool,
    pub distro_api: Arc<DistributionApi>,
    pub distro: Option<HeliosDistribution>,

    pub view: View,
    pub previous_view: View,
    pub settings_tab: SettingsTab,
    pub overlay: Option<Overlay>,

    pub loading_visible: bool,
    pub loading_fading: bool,
    pub main_visible: bool,
    pub main_seq: u64,
    pub view_seq: u64,
    pub fatal: bool,
    pub frame_bar_bg: bool,
    pub bkid: usize,

    pub server_players: Option<(u32, u32)>,
    pub mojang_statuses: Vec<MojangStatus>,
    pub mojang_overall: String,
    pub mojang_hover: bool,
    pub news_alert: bool,

    pub news_state: NewsState,
    pub news_index: usize,
    pub news_open: bool,

    pub launch: LaunchState,

    pub username_input: Entity<TextInput>,
    pub password_input: Entity<TextInput>,
    pub width_input: Entity<TextInput>,
    pub height_input: Entity<TextInput>,
    pub jvm_input: Entity<TextInput>,
    pub ms_code_input: Entity<TextInput>,
    pub offline_input: Entity<TextInput>,
    pub username_error: bool,
    pub password_error: bool,
    pub offline_error: bool,
    pub remember_me: bool,
    pub login_loading: bool,
    pub login_cancel_target: Option<View>,
    pub ms_gen: u64,
    pub ms_cancel: Arc<std::sync::atomic::AtomicBool>,
    pub ms_login_url: String,
    pub last_title_click_ms: i64,

    pub settings: SettingsUi,
    pub log_buf: Arc<Mutex<Vec<String>>>,
    _subs: Vec<Subscription>,
}

pub fn open_url(url: &str) {
    let url = url.to_string();
    // Never block the UI event loop while the shell launches the default browser.
    std::thread::spawn(move || {
        if let Err(e) = opener::open(&url) {
            log::warn!("Failed to open url {}: {}", url, e);
        }
    });
}

impl LauncherApp {
    pub fn new(
        launcher_dir: PathBuf,
        config: Config,
        first_launch: bool,
        distro_api: Arc<DistributionApi>,
        bkid: usize,
        cx: &mut Context<Self>,
    ) -> Self {
        let username_input = cx.new(|cx| {
            TextInput::new("", lang::ejs("login.loginEmailPlaceholder", &[]), cx)
                .center(true)
                .font_size(10.0)
        });
        let password_input = cx.new(|cx| {
            TextInput::new("", lang::ejs("login.loginPasswordPlaceholder", &[]), cx)
                .center(true)
                .font_size(10.0)
                .masked(true)
        });
        let width_val = config.settings.game.res_width.to_string();
        let height_val = config.settings.game.res_height.to_string();
        let width_input = cx.new(|cx| TextInput::new(width_val, "", cx).font_size(12.0));
        let height_input = cx.new(|cx| TextInput::new(height_val, "", cx).font_size(12.0));
        let jvm_input = cx.new(|cx| TextInput::new("", "", cx).font_size(12.0));
        let ms_code_input = cx.new(|cx| TextInput::new("", "Paste redirect URL or code here", cx).font_size(12.0));
        let offline_input = cx.new(|cx| {
            TextInput::new("", lang::ejs("loginOffline.usernamePlaceholder", &[]), cx)
                .center(true)
                .font_size(10.0)
        });

        let mut subs = Vec::new();
        subs.push(cx.observe(&offline_input, |_this: &mut Self, _input, cx| {
            cx.notify();
        }));
        subs.push(cx.observe(&ms_code_input, |_this: &mut Self, _input, cx| {
            cx.notify();
        }));
        subs.push(cx.observe(&username_input, |_this: &mut Self, _input, cx| {
            cx.notify();
        }));
        subs.push(cx.observe(&password_input, |_this: &mut Self, _input, cx| {
            cx.notify();
        }));
        subs.push(cx.observe(&width_input, |this: &mut Self, input, cx| {
            let val = input.read(cx).text();
            let ok = !val.trim().is_empty()
                && val.trim().parse::<i64>().map(|v| v >= 0).unwrap_or(false);
            this.settings.width_invalid = !ok;
            cx.notify();
        }));
        subs.push(cx.observe(&height_input, |this: &mut Self, input, cx| {
            let val = input.read(cx).text();
            let ok = !val.trim().is_empty()
                && val.trim().parse::<i64>().map(|v| v >= 0).unwrap_or(false);
            this.settings.height_invalid = !ok;
            cx.notify();
        }));
        subs.push(cx.observe(&jvm_input, |this: &mut Self, _input, cx| {
            let _ = this;
            cx.notify();
        }));

        let log_buf: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        crate::logger::set_buffer(log_buf.clone());

        LauncherApp {
            launcher_dir,
            config,
            first_launch,
            distro_api,
            distro: None,
            view: View::Welcome,
            previous_view: View::Landing,
            settings_tab: SettingsTab::Account,
            overlay: None,
            loading_visible: true,
            loading_fading: false,
            main_visible: false,
            main_seq: 0,
            view_seq: 0,
            fatal: false,
            frame_bar_bg: false,
            bkid,
            server_players: None,
            mojang_statuses: mojang::default_statuses(),
            mojang_overall: "grey".into(),
            mojang_hover: false,
            news_alert: false,
            news_state: NewsState::Idle,
            news_index: 0,
            news_open: false,
            launch: LaunchState::Idle,
            username_input,
            password_input,
            width_input,
            height_input,
            jvm_input,
            ms_code_input,
            offline_input,
            username_error: false,
            password_error: false,
            offline_error: false,
            remember_me: true,
            login_loading: false,
            login_cancel_target: None,
            ms_gen: 0,
            ms_cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ms_login_url: String::new(),
            last_title_click_ms: 0,
            settings: SettingsUi {
                width_invalid: false,
                height_invalid: false,
                jvm_invalid: false,
                exec_details_ok: None,
                exec_details_text: String::new(),
                mods: ModsUi::default(),
                ram_drag: None,
                logs_open: false,
                logs_text: String::new(),
                update: UpdateStatus::Idle,
                releases: Vec::new(),
                release_notes_loaded: false,
                instances: Vec::new(),
                instances_loading: false,
                instances_loaded: false,
            },
            log_buf,
            _subs: subs,
        }
    }

    // -----------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------

    pub fn current_server(&self) -> Option<HeliosServer> {
        let distro = self.distro.as_ref()?;
        let id = self.config.selected_server.clone()?;
        distro.server_by_id(&id).cloned()
    }

    pub fn selected_account(&self) -> Option<helios_core::config::AuthAccount> {
        self.config.selected_account_obj().cloned()
    }

    pub fn save_config(&self) {
        if let Err(e) = self.config.save(&self.launcher_dir) {
            log::error!("Failed to save config: {}", e);
        }
    }

    /// Switches between the Leve (essential mods only) and Completo (all mods)
    /// graphics presets. Applies to the next launch; the Mods tab list is
    /// refreshed so optional toggles reflect the active preset.
    pub fn set_graphics_mode(&mut self, mode: GraphicsMode, cx: &mut Context<Self>) {
        if self.config.graphics_mode == mode {
            return;
        }
        self.config.graphics_mode = mode;
        self.save_config();
        log::info!("Graphics mode changed to {:?}", mode);
        self.refresh_mods_tab(cx);
        cx.notify();
    }

    /// Switches the active view and restarts the entrance fade animation.
    pub fn switch_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.view_seq = self.view_seq.wrapping_add(1);
        cx.notify();
    }

    pub fn set_busy(&mut self, detail: &str, percent: u32) {
        self.launch = LaunchState::Busy {
            percent,
            detail: detail.to_string(),
        };
    }

    pub fn set_launch_percent(&mut self, percent: u32) {
        if let LaunchState::Busy { percent: p, .. } = &mut self.launch {
            *p = percent.min(100);
        }
    }

    pub fn set_launch_detail(&mut self, detail: &str) {
        if let LaunchState::Busy { detail: d, .. } = &mut self.launch {
            *d = detail.to_string();
        }
    }

    pub fn launch_idle(&mut self) {
        self.launch = LaunchState::Idle;
    }

    pub fn show_alert(
        &mut self,
        title: impl Into<String>,
        desc: impl Into<String>,
        ack_label: impl Into<String>,
        ack: OverlayCmd,
        dismiss: Option<(String, OverlayCmd)>,
    ) {
        let (dismiss_label, dismiss_cmd) = match dismiss {
            Some((l, c)) => (Some(l), c),
            None => (None, OverlayCmd::Close),
        };
        self.overlay = Some(Overlay::Alert {
            title: title.into(),
            desc: desc.into(),
            ack_label: ack_label.into(),
            dismiss_label,
            ack,
            dismiss: dismiss_cmd,
        });
    }

    pub fn show_launch_failure(&mut self, title: String, desc: String) {
        let ok = lang::js("landing.launch.okay", &[]);
        self.show_alert(title, desc, ok, OverlayCmd::Close, None);
        self.launch_idle();
    }

    // -----------------------------------------------------------------
    // Startup
    // -----------------------------------------------------------------

    pub fn start_init(&mut self, cx: &mut Context<Self>) {
        launch::cleanup_temp_natives();
        let api = self.distro_api.clone();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { api.load_initial().map_err(|e| e.to_string()) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(distro) => app.on_distro_loaded(distro, cx),
                Err(e) => {
                    log::error!("Failed to load distribution index: {}", e);
                    app.fatal = true;
                    app.loading_visible = false;
                    app.show_alert(
                        lang::js("uibinder.startup.fatalErrorTitle", &[]),
                        lang::js("uibinder.startup.fatalErrorMessage", &[]),
                        lang::js("uibinder.startup.closeButton", &[]),
                        OverlayCmd::Quit,
                        None,
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn on_distro_loaded(&mut self, distro: HeliosDistribution, cx: &mut Context<Self>) {
        let data_dir = self.config.data_directory();
        self.distro_api
            .set_dirs(&paths::common_dir(&data_dir), &paths::instance_dir(&data_dir));
        self.distro = Some(distro.clone());
        let removed = mods::prune_shadow_dropins(&distro, &paths::instance_dir(&data_dir));
        if removed > 0 {
            log::info!("Removed {} stale drop-in mod(s) now managed by the distribution.", removed);
        }

        let selected_ok = self
            .config
            .selected_server
            .as_ref()
            .map(|id| distro.server_by_id(id).is_some())
            .unwrap_or(false);
        if !selected_ok {
            if let Some(main) = distro.main_server() {
                self.config.selected_server = Some(main.raw.id.clone());
            }
        }
        mods::sync_mod_configurations(&distro, &mut self.config);
        for serv in &distro.servers {
            self.config.ensure_java_config(
                &serv.raw.id,
                &serv.effective_java.as_props(),
                serv.raw.java_options.as_ref().and_then(|j| j.ram.as_ref()),
            );
        }
        self.save_config();

        self.main_visible = true;
        self.main_seq = self.main_seq.wrapping_add(1);
        let is_logged_in = !self.config.authentication_database.is_empty();
        if self.first_launch {
            self.switch_view(View::Welcome, cx);
        } else if is_logged_in {
            self.switch_view(View::Landing, cx);
        } else {
            self.login_cancel_target = None;
            self.switch_view(View::LoginOptions, cx);
        }

        self.load_settings_inputs(cx);
        self.refresh_mods_tab(cx);
        self.populate_java_details(cx);
        self.refresh_server_status(cx);
        self.init_news(cx);
        self.check_for_updates(false, cx);
        self.auto_update(cx);
        self.resume_running_game(cx);

        if !self.first_launch && is_logged_in {
            self.validate_selected_account(cx);
        }

        // No entrance animation: drop the loading overlay as soon as the UI exists.
        self.loading_visible = false;
        self.frame_bar_bg = true;
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_weak, cx| loop {
            cx.background_executor().timer(Duration::from_secs(300)).await;
            if weak
                .update(cx, |app, cx| app.refresh_server_status(cx))
                .is_err()
            {
                break;
            }
        })
        .detach();


    }

    pub fn load_settings_inputs(&mut self, cx: &mut Context<Self>) {
        let w = self.config.settings.game.res_width.to_string();
        let h = self.config.settings.game.res_height.to_string();
        let jvm = self
            .current_server()
            .and_then(|s| self.config.java_config(&s.raw.id).map(|j| j.jvm_options.join(" ")))
            .unwrap_or_default();
        let width_input = self.width_input.clone();
        let height_input = self.height_input.clone();
        let jvm_input = self.jvm_input.clone();
        width_input.update(cx, |inp, cx| inp.set_text_silent(&w, cx));
        height_input.update(cx, |inp, cx| inp.set_text_silent(&h, cx));
        jvm_input.update(cx, |inp, cx| inp.set_text_silent(&jvm, cx));
    }

    // -----------------------------------------------------------------
    // Statuses / News / Updates
    // -----------------------------------------------------------------

    pub fn refresh_server_status(&mut self, cx: &mut Context<Self>) {
        let Some(server) = self.current_server() else {
            self.server_players = None;
            return;
        };
        let host = server.hostname.clone();
        let port = server.port;
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { get_server_status(47, &host, port).ok() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.server_players = res
                    .filter(|s| s.online)
                    .map(|s| (s.online_players, s.max_players));
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_mojang_statuses(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let statuses = cx
                .background_executor()
                .spawn(async move { mojang::fetch_statuses() })
                .await;
            let overall = mojang::aggregate_status(&statuses).to_string();
            let _ = this.update(cx, |app, cx| {
                app.mojang_statuses = statuses;
                app.mojang_overall = overall;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn init_news(&mut self, cx: &mut Context<Self>) {
        let Some(distro) = self.distro.clone() else {
            return;
        };
        let rss = distro.raw.rss.clone().unwrap_or_default();
        if rss.is_empty() {
            self.news_state = NewsState::None;
            return;
        }
        self.news_state = NewsState::Loading;
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { news::load_news(&rss) })
                .await;
            let _ = this.update(cx, |app, cx| app.on_news_loaded(res, cx));
        })
        .detach();
    }

    fn on_news_loaded(&mut self, res: Option<Vec<NewsArticle>>, cx: &mut Context<Self>) {
        match res {
            None => {
                self.news_state = NewsState::Failed;
            }
            Some(list) if list.is_empty() => {
                self.config.news_cache.date = None;
                self.config.news_cache.content = None;
                self.config.news_cache.dismissed = false;
                self.save_config();
                self.news_state = NewsState::None;
            }
            Some(list) => {
                let hash = util::hash_bytes(list[0].content.as_bytes(), HashAlgo::SHA1);
                let cached_content = self
                    .config
                    .news_cache
                    .content
                    .as_ref()
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let cached_date = self.config.news_cache.date.clone();
                let mut is_new = false;
                let mut show_alert = false;
                if cached_date.is_some() && cached_content.is_some() {
                    if cached_content.as_deref() != Some(hash.as_str()) {
                        is_new = true;
                        show_alert = true;
                    } else if !self.config.news_cache.dismissed {
                        is_new = true;
                        show_alert = true;
                    }
                } else {
                    is_new = true;
                    show_alert = true;
                }
                if is_new {
                    self.config.news_cache.date = Some(serde_json::json!(util::now_ms()));
                    self.config.news_cache.content = Some(serde_json::json!(hash));
                    self.config.news_cache.dismissed = false;
                    self.save_config();
                }
                if show_alert {
                    self.news_alert = true;
                }
                self.news_index = 0;
                self.news_state = NewsState::Ready(list);
            }
        }
        cx.notify();
    }

    pub fn news_retry(&mut self, cx: &mut Context<Self>) {
        self.news_state = NewsState::Loading;
        cx.notify();
        self.init_news(cx);
    }

    pub fn toggle_news(&mut self, cx: &mut Context<Self>) {
        self.news_open = !self.news_open;
        if self.news_open && self.news_alert {
            self.news_alert = false;
            self.config.news_cache.dismissed = true;
            self.save_config();
        }
        cx.notify();
    }

    /// When the launcher is reopened while the game launched earlier is still
    /// running (detached), restore the RUNNING state from the pid file and
    /// watch the process until it exits.
    pub fn resume_running_game(&mut self, cx: &mut Context<Self>) {
        let data_dir = self.config.data_directory();
        let Some(server) = self.current_server() else {
            return;
        };
        let pid_file = paths::instance_dir(&data_dir)
            .join(&server.raw.id)
            .join("arkamonbr-game.pid");
        let Ok(txt) = std::fs::read_to_string(&pid_file) else {
            return;
        };
        let Ok(pid) = txt.trim().parse::<u32>() else {
            let _ = std::fs::remove_file(&pid_file);
            return;
        };
        if !crate::winops::process_alive(pid) {
            let _ = std::fs::remove_file(&pid_file);
            return;
        }
        log::info!("Game is already running (pid {}); resuming RUNNING state.", pid);
        self.launch = LaunchState::Running { pid };
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            if !crate::winops::process_alive(pid) {
                let _ = std::fs::remove_file(&pid_file);
                let _ = this.update(cx, |app, cx| {
                    if matches!(app.launch, LaunchState::Running { .. }) {
                        app.launch_idle();
                        cx.notify();
                    }
                });
                break;
            }
        })
        .detach();
    }

    /// Manual "Update Now" from the Updates tab: downloads the latest release
    /// in the background, swaps the exe and restarts (no browser/GitHub visit).
    pub fn apply_update_now(&mut self, cx: &mut Context<Self>) {
        if matches!(self.launch, LaunchState::Busy { .. }) {
            return;
        }
        let version_hint = match &self.settings.update {
            UpdateStatus::Available { release, .. } => {
                release.tag.trim().trim_start_matches('v').to_string()
            }
            _ => String::new(),
        };
        self.settings.update = UpdateStatus::Updating { version: version_hint };
        cx.notify();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { crate::updater::check_download_latest() })
                .await;
            let Some((version, path)) = found else {
                let _ = this.update(cx, |app, cx| {
                    log::warn!("Update Now: no update available or download failed.");
                    app.settings.update = UpdateStatus::Error("download failed".to_string());
                    cx.notify();
                });
                return;
            };
            this.update(cx, |app, cx| {
                app.save_config();
                log::info!("Update Now: applying v{}, restarting...", version);
                if crate::updater::apply_update(&path) {
                    cx.quit();
                } else {
                    app.settings.update = UpdateStatus::Error("could not apply update".to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Self-update: when a newer GitHub release is published, downloads its
    /// ArkamonBR.exe and restarts into it automatically (waits while idle).
    pub fn auto_update(&mut self, cx: &mut Context<Self>) {
        if cfg!(debug_assertions)
            || std::env::var("ARK_DISABLE_AUTOUPDATE").ok().as_deref() == Some("1")
        {
            return;
        }
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { crate::updater::check_download_latest() })
                .await;
            let Some((version, path)) = found else {
                return;
            };
            // Do not cut off an in-flight game launch/validation.
            let mut checks = 0;
            loop {
                let busy = this.update(cx, |app, _| {
                    matches!(app.launch, LaunchState::Busy { .. })
                });
                if !busy {
                    break;
                }
                checks += 1;
                if checks > 90 {
                    log::info!("Auto-update: launcher busy for too long; will apply on next start.");
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(2))
                    .await;
            }
            this.update(cx, |app, cx| {
                app.save_config();
                log::info!("Auto-update: applying v{}, restarting...", version);
                if crate::updater::apply_update(&path) {
                    cx.quit();
                } else {
                    log::warn!("Auto-update: could not apply v{}; continuing on current version.", version);
                }
            });
        })
        .detach();
    }

    pub fn check_for_updates(&mut self, _manual: bool, cx: &mut Context<Self>) {
        if matches!(self.settings.update, UpdateStatus::Checking) {
            return;
        }
        self.settings.update = UpdateStatus::Checking;
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let resp = util::http_quick()
                        .get("https://api.github.com/repos/PLNastalli/ArkamonBR/releases?per_page=20")
                        .send()
                        .map_err(|e| e.to_string())?;
                    if !resp.status().is_success() {
                        return Err(format!("HTTP {}", resp.status()));
                    }
                    resp.json::<Vec<GithubRelease>>().map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(releases) => {
                        let current = semver::Version::parse(LAUNCHER_VERSION).ok();
                        let allow_pre = app.config.settings.launcher.allow_prerelease;
                        let latest_stable = releases.iter().find(|r| !r.prerelease).cloned();
                        let latest_any = releases.first().cloned();
                        let candidate = if allow_pre {
                            latest_any.clone()
                        } else {
                            latest_stable.clone().or(latest_any.clone())
                        };
                        app.settings.releases = releases;
                        app.settings.release_notes_loaded = true;
                        if let (Some(cur), Some(cand)) = (current, candidate.clone()) {
                            let tag = cand.tag.trim_start_matches('v').to_string();
                            if let Ok(v) = semver::Version::parse(&tag) {
                                if v > cur {
                                    app.settings.update = UpdateStatus::Available {
                                        prerelease: cand.prerelease,
                                        release: cand.clone(),
                                    };
                                } else {
                                    app.settings.update = UpdateStatus::UpToDate {
                                        version: LAUNCHER_VERSION.to_string(),
                                        release: latest_stable.or(Some(cand)),
                                    };
                                }
                            } else {
                                app.settings.update = UpdateStatus::UpToDate {
                                    version: LAUNCHER_VERSION.to_string(),
                                    release: Some(cand),
                                };
                            }
                        } else {
                            app.settings.update = UpdateStatus::UpToDate {
                                version: LAUNCHER_VERSION.to_string(),
                                release: latest_any,
                            };
                        }
                    }
                    Err(e) => {
                        log::warn!("Update check failed: {}", e);
                        app.settings.update = UpdateStatus::Error(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // -----------------------------------------------------------------
    // Settings helpers
    // -----------------------------------------------------------------

    pub fn refresh_mods_tab(&mut self, _cx: &mut Context<Self>) {
        let Some(server) = self.current_server() else {
            self.settings.mods = ModsUi::default();
            return;
        };
        let server_id = server.raw.id.clone();
        let version = server.raw.minecraft_version.clone();
        let modules = server.modules.clone();
        let mod_cfg = self.config.get_mod_configuration(&server_id).cloned();
        let inst_dir = self.config.instance_directory().join(&server_id);
        let conf_val = mod_cfg
            .as_ref()
            .map(|c| {
                serde_json::Value::Object(c.mods.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            })
            .unwrap_or(serde_json::Value::Null);
        let (mut req, mut opt) = mods::parse_mods_for_ui(&modules, &conf_val);
        if self.config.graphics_mode == GraphicsMode::Leve {
            // Leve mode only loads required modules: show optional ones as off.
            mods::mark_all_disabled(&mut req);
            mods::mark_all_disabled(&mut opt);
        }
        let dropin = mods::scan_dropin_mods(&inst_dir.join("mods"), &version);
        let shaders = mods::scan_shaderpacks(&inst_dir);
        let shader_selected = mods::get_enabled_shaderpack(&inst_dir);
        let m = &mut self.settings.mods;
        m.req = req;
        m.opt = opt;
        m.dropin = dropin;
        m.shaders = shaders;
        m.shader_selected = shader_selected;
        m.shader_dropdown_open = false;
        m.loaded_server = server_id;
    }

    pub fn populate_java_details(&mut self, cx: &mut Context<Self>) {
        let Some(server) = self.current_server() else {
            return;
        };
        let server_id = server.raw.id.clone();
        let supported = server.effective_java.supported.clone();
        let exec = self
            .config
            .java_config(&server_id)
            .and_then(|j| j.executable.clone());
        let Some(exec) = exec else {
            self.settings.exec_details_ok = Some(false);
            self.settings.exec_details_text = lang::js("settings.java.invalidSelection", &[]);
            return;
        };
        self.settings.exec_details_ok = None;
        self.settings.exec_details_text = String::new();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let p = PathBuf::from(&exec);
                    java::validate_selected_jvm(&p, &supported)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Some(d) => {
                        app.settings.exec_details_ok = Some(true);
                        app.settings.exec_details_text = lang::js(
                            "settings.java.selectedJava",
                            &[("version", &d.semver_str), ("vendor", &d.vendor)],
                        );
                    }
                    None => {
                        app.settings.exec_details_ok = Some(false);
                        app.settings.exec_details_text =
                            lang::js("settings.java.invalidSelection", &[]);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn save_settings_values(&mut self, cx: &mut Context<Self>) {
        let w = self.width_input.read(cx).text();
        let h = self.height_input.read(cx).text();
        if let Ok(v) = w.trim().parse::<u32>() {
            self.config.settings.game.res_width = v;
        }
        if let Ok(v) = h.trim().parse::<u32>() {
            self.config.settings.game.res_height = v;
        }
        let jvm = self.jvm_input.read(cx).text();
        let opts: Vec<String> = jvm.split_whitespace().map(String::from).collect();
        if let Some(server) = self.current_server() {
            let sid = server.raw.id.clone();
            if let Some(jc) = self.config.java_config_mut(&sid) {
                jc.jvm_options = opts;
            }
        }
        self.save_config();
    }

    pub fn settings_save_disabled(&self) -> bool {
        self.settings.width_invalid || self.settings.height_invalid
    }
}

/// Generic helper: runs blocking `work` on the background executor while
/// streaming integer progress values into `on_progress`, then calls `on_done`
/// on the foreground with the result.
pub fn spawn_progress<T: Send + 'static>(
    cx: &mut Context<LauncherApp>,
    work: impl FnOnce(&(dyn Fn(u32) + Send + Sync)) -> T + Send + 'static,
    mut on_progress: impl FnMut(&mut LauncherApp, u32) + 'static,
    on_done: impl FnOnce(&mut LauncherApp, T, &mut Context<LauncherApp>) + 'static,
) {
    enum Msg<T> {
        Progress(u32),
        Done(T),
    }
    let (tx, rx) = std::sync::mpsc::channel::<Msg<T>>();
    let tx_work = Mutex::new(tx.clone());
    cx.background_executor()
        .spawn(async move {
            let cb = move |p: u32| {
                if let Ok(guard) = tx_work.lock() {
                    let _ = guard.send(Msg::Progress(p));
                }
            };
            let result = work(&cb);
            let _ = tx.send(Msg::Done(result));
        })
        .detach();
    let mut on_done = Some(on_done);
    cx.spawn(async move |weak, cx| loop {
        let mut done: Option<T> = None;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Msg::Progress(p) => {
                    let _ = weak.update(cx, |app, cx| {
                        on_progress(app, p);
                        cx.notify();
                    });
                }
                Msg::Done(r) => {
                    done = Some(r);
                    break;
                }
            }
        }
        if let Some(r) = done {
            if let Some(cb) = on_done.take() {
                let _ = weak.update(cx, |app, cx| {
                    cb(app, r, cx);
                    cx.notify();
                });
            }
            break;
        }
        cx.background_executor().timer(Duration::from_millis(60)).await;
    })
    .detach();
}
pub enum DialogMode {
    Files { filter_name: String, exts: Vec<String>, multiple: bool },
    Folder,
}

/// Opens a native file/folder dialog on a worker thread (never blocks the GPUI
/// event loop) and invokes `on_done` back on the foreground.
pub fn spawn_file_dialog(
    cx: &mut Context<LauncherApp>,
    title: String,
    mode: DialogMode,
    on_done: impl FnOnce(&mut LauncherApp, Option<Vec<PathBuf>>, &mut Context<LauncherApp>) + 'static,
) {
    let (tx, rx) = std::sync::mpsc::channel::<Option<Vec<PathBuf>>>();
    std::thread::spawn(move || {
        let mut dlg = rfd::FileDialog::new().set_title(title);
        let res = match mode {
            DialogMode::Files { filter_name, exts, multiple } => {
                let refs: Vec<&str> = exts.iter().map(|s| s.as_str()).collect();
                dlg = dlg.add_filter(filter_name, &refs);
                if multiple {
                    dlg.pick_files()
                } else {
                    dlg.pick_file().map(|p| vec![p])
                }
            }
            DialogMode::Folder => dlg.pick_folder().map(|p| vec![p]),
        };
        let _ = tx.send(res);
    });
    cx.spawn(async move |weak, cx| {
        let result: Option<Vec<PathBuf>> = loop {
            match rx.try_recv() {
                Ok(r) => break r,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break None,
            }
            cx.background_executor().timer(Duration::from_millis(80)).await;
        };
        let _ = weak.update(cx, |app, cx| {
            on_done(app, result, cx);
            cx.notify();
        });
    })
    .detach();
}
