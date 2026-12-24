use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::Duration;

use gpui::{AppContext, Context};
use helios_core::auth::{self, AuthEntry, DevicePoll};
use helios_core::config::{GraphicsMode, JavaConfig, gb_to_ram_label};
use helios_core::discord::{self, DiscordConfig};
use helios_core::distro::{HeliosDistribution, HeliosServer};
use helios_core::download::{download_assets, download_file, Asset};
use helios_core::java;
use helios_core::lang;
use helios_core::launch::{self, LaunchInputs, LaunchPlan};
use helios_core::mods;
use helios_core::mojang::{self};
use helios_core::paths;
use helios_core::util::{self, LAUNCHER_VERSION};

use crate::app::{
    AccountAfterSelect, LauncherApp, LaunchState, Overlay, OverlayCmd, SettingsTab, View,
    spawn_progress,
};
use crate::input::TextInput;

enum DevMsg {
    P(u32),
    Done(Result<String, String>),
}

impl LauncherApp {
    // -----------------------------------------------------------------
    // Auth
    // -----------------------------------------------------------------

    pub fn validate_selected_account(&mut self, cx: &mut Context<Self>) {
        let Some(acc) = self.selected_account() else {
            return;
        };
        let mut cfg = self.config.clone();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let (valid, cfg2) = cx
                .background_executor()
                .spawn(async move {
                    let ok = auth::validate_selected_account(&mut cfg);
                    (ok, cfg)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.config = cfg2;
                if valid {
                    app.save_config();
                } else {
                    app.config.remove_auth_account(&acc.uuid);
                    app.save_config();
                    let remaining = app.config.authentication_database.len();
                    let title = lang::js("uibinder.validateAccount.failedMessageTitle", &[]);
                    let desc = if remaining > 0 {
                        lang::js(
                            "uibinder.validateAccount.failedMessage",
                            &[("account", &acc.display_name)],
                        )
                    } else {
                        lang::js(
                            "uibinder.validateAccount.failedMessageSelectAnotherAccount",
                            &[("account", &acc.display_name)],
                        )
                    };
                    let ack = lang::js("uibinder.validateAccount.loginButton", &[]);
                    let dismiss = if remaining > 0 {
                        Some((
                            lang::js("uibinder.validateAccount.selectAnotherAccountButton", &[]),
                            OverlayCmd::SelectAnotherAccount,
                        ))
                    } else {
                        None
                    };
                    if app.view == View::Landing {
                        app.switch_view(View::LoginOptions, cx);
                        app.login_cancel_target = None;
                    }
                    app.show_alert(title, desc, ack, OverlayCmd::OpenLoginOptions, dismiss);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn submit_offline_login(&mut self, cx: &mut Context<Self>) {
        let name = self.offline_input.read(cx).text();
        let name = name.trim().to_string();
        if !auth::is_valid_offline_username(&name) {
            self.offline_error = true;
            cx.notify();
            return;
        }
        self.offline_error = false;
        auth::add_offline_account(&mut self.config, &name);
        self.save_config();
        if self.view == View::Settings {
            self.settings_tab = SettingsTab::Account;
            self.login_cancel_target = None;
            self.switch_view(View::Settings, cx);
            self.populate_java_details(cx);
            cx.notify();
        } else {
            self.enter_landing(cx);
        }
    }

    pub fn enter_landing(&mut self, cx: &mut Context<Self>) {
        self.switch_view(View::Landing, cx);
        self.login_cancel_target = None;
        self.news_open = false;
        self.login_loading = false;
        self.refresh_server_status(cx);
        self.refresh_mods_tab(cx);
        cx.notify();
    }

    pub fn submit_mojang_login(&mut self, cx: &mut Context<Self>) {
        if self.login_loading {
            return;
        }
        let username = self.username_input.read(cx).text();
        let password = self.password_input.read(cx).text();
        self.username_error = username.trim().is_empty();
        self.password_error = password.is_empty();
        if self.username_error || self.password_error {
            cx.notify();
            return;
        }
        self.login_loading = true;
        cx.notify();
        let client_token = self.config.get_or_create_client_token();
        self.save_config();
        let username_for_bg = username.clone();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { auth::mojang_authenticate(&username_for_bg, &password, &client_token) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.login_loading = false;
                match res {
                    Ok(session) => {
                        if let Some(profile) = session.selected_profile {
                            app.config.add_mojang_auth_account(
                                &profile.id,
                                &session.access_token,
                                &username,
                                &profile.name,
                            );
                            if app.config.client_token.is_none() {
                                app.config.client_token = Some(session.client_token.clone());
                            }
                            app.save_config();
                            app.password_input.update(cx, |i, cx| i.set_text_silent("", cx));
                            app.enter_landing(cx);
                        } else {
                            let err = auth::MojangErrorCode::NotPaid.displayable();
                            let ok = lang::js("landing.launch.okay", &[]);
                            app.show_alert(err.title, err.desc, ok, OverlayCmd::Close, None);
                        }
                    }
                    Err(code) => {
                        let err = code.displayable();
                        let ok = lang::js("landing.launch.okay", &[]);
                        app.show_alert(err.title, err.desc, ok, OverlayCmd::Close, None);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_ms_login(&mut self, cx: &mut Context<Self>) {
        use std::sync::atomic::{AtomicBool, Ordering};
        self.ms_gen = self.ms_gen.wrapping_add(1);
        let gen_id = self.ms_gen;
        let login = match auth::ms_start_loopback_login(auth::LOOPBACK_CLIENT_ID) {
            Ok(l) => l,
            Err(e) => {
                let ok = lang::js("landing.launch.okay", &[]);
                self.show_alert(e.title, e.desc, ok, OverlayCmd::Close, None);
                cx.notify();
                return;
            }
        };
        crate::app::open_url(&login.url);
        self.ms_login_url = login.url.clone();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        self.ms_cancel = cancel.clone();
        self.overlay = Some(Overlay::MsLogin {
            status: lang::js("waiting.waitingText", &[]),
            error: None,
            busy: true,
        });
        cx.notify();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let flow = cx
                .background_executor()
                .spawn(async move {
                    let flag = cancel;
                    let (code, redirect_uri) = login.wait(
                        std::time::Duration::from_secs(300),
                        &move || flag.load(Ordering::SeqCst),
                    )?;
                    auth::full_microsoft_auth_flow(
                        auth::LOOPBACK_CLIENT_ID,
                        AuthEntry::LoopbackCode { code: &code, redirect_uri: &redirect_uri },
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.ms_gen != gen_id {
                    return;
                }
                match flow {
                    Ok(res) => {
                        let now = util::now_ms();
                        let mc_exp = now + (res.mc_expires_in - 10) * 1000;
                        let ms_exp = now + (res.ms_expires_in - 10) * 1000;
                        app.config.add_microsoft_auth_account(
                            &res.profile_uuid,
                            &res.mc_access_token,
                            &res.profile_name,
                            mc_exp,
                            &res.ms_access_token,
                            &res.ms_refresh_token,
                            ms_exp,
                        );
                        app.save_config();
                        app.ms_gen = app.ms_gen.wrapping_add(1);
                        app.overlay = None;
                        app.login_loading = false;
                        if app.view == View::Settings {
                            app.settings_tab = SettingsTab::Account;
                            app.populate_java_details(cx);
                        } else {
                            app.enter_landing(cx);
                        }
                    }
                    Err(e) => {
                        app.ms_gen = app.ms_gen.wrapping_add(1);
                        app.overlay = None;
                        let ok = lang::js("landing.launch.okay", &[]);
                        app.show_alert(e.title, e.desc, ok, OverlayCmd::Close, None);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn submit_ms_code(&mut self, cx: &mut Context<Self>) {
        let raw = self.ms_code_input.read(cx).text();
        let Some(code) = auth::extract_auth_code(&raw) else {
            self.overlay = Some(Overlay::MsLogin {
                status: lang::js("waiting.waitingText", &[]),
                error: Some(
                    "Paste the redirect URL (or the code value) from your browser.".into(),
                ),
                busy: false,
            });
            cx.notify();
            return;
        };
        let gen_id = self.ms_gen;
        self.overlay = Some(Overlay::MsLogin {
            status: lang::js("waiting.waitingText", &[]),
            error: None,
            busy: true,
        });
        cx.notify();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let flow = cx
                .background_executor()
                .spawn(async move {
                    auth::full_microsoft_auth_flow(
                        auth::DEFAULT_AZURE_CLIENT_ID,
                        AuthEntry::Code(&code),
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.ms_gen != gen_id {
                    return;
                }
                match flow {
                    Ok(res) => {
                        let now = util::now_ms();
                        let mc_exp = now + (res.mc_expires_in - 10) * 1000;
                        let ms_exp = now + (res.ms_expires_in - 10) * 1000;
                        app.config.add_microsoft_auth_account(
                            &res.profile_uuid,
                            &res.mc_access_token,
                            &res.profile_name,
                            mc_exp,
                            &res.ms_access_token,
                            &res.ms_refresh_token,
                            ms_exp,
                        );
                        app.save_config();
                        app.ms_gen = app.ms_gen.wrapping_add(1);
                        app.overlay = None;
                        app.login_loading = false;
                        if app.view == View::Settings {
                            app.settings_tab = SettingsTab::Account;
                            app.populate_java_details(cx);
                        } else {
                            app.enter_landing(cx);
                        }
                    }
                    Err(e) => {
                        app.ms_gen = app.ms_gen.wrapping_add(1);
                        app.overlay = None;
                        let ok = lang::js("landing.launch.okay", &[]);
                        app.show_alert(e.title, e.desc, ok, OverlayCmd::Close, None);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn cancel_ms_login(&mut self, cx: &mut Context<Self>) {
        self.ms_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        self.ms_gen = self.ms_gen.wrapping_add(1);
        self.overlay = None;
        cx.notify();
    }

    pub fn open_login_options_from_overlay(&mut self, cx: &mut Context<Self>) {
        self.overlay = None;
        let had_accounts = !self.config.authentication_database.is_empty();
        self.login_cancel_target = if had_accounts { Some(View::Landing) } else { None };
        self.switch_view(View::LoginOptions, cx);
        cx.notify();
    }

    pub fn select_first_remaining_account(&mut self, cx: &mut Context<Self>) {
        self.overlay = None;
        if let Some((uuid, _)) = self.config.authentication_database.first() {
            let uuid = uuid.clone();
            let acc = self.config.set_selected_account(&uuid);
            self.save_config();
            if acc.is_some() {
                self.validate_selected_account(cx);
            }
        }
        cx.notify();
    }

    pub fn request_logout(&mut self, uuid: String, cx: &mut Context<Self>) {
        let count = self.config.authentication_database.len();
        if count <= 1 {
            let title = lang::js("settings.authAccountLogout.lastAccountWarningTitle", &[]);
            let msg = lang::js("settings.authAccountLogout.lastAccountWarningMessage", &[]);
            let confirm = lang::js("settings.authAccountLogout.confirmButton", &[]);
            let cancel = lang::js("settings.authAccountLogout.cancelButton", &[]);
            self.show_alert(
                title,
                msg,
                confirm,
                OverlayCmd::ConfirmLogout { uuid, is_last: true },
                Some((cancel, OverlayCmd::Close)),
            );
            cx.notify();
            return;
        }
        self.process_logout(uuid, false, cx);
    }

    pub fn process_logout(&mut self, uuid: String, is_last: bool, cx: &mut Context<Self>) {
        let Some(acc) = self.config.get_auth_account(&uuid).cloned() else {
            return;
        };
        if acc.is_microsoft() {
            crate::app::open_url("https://login.microsoftonline.com/common/oauth2/v2.0/logout");
        }
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let remove_ok = if acc.is_microsoft() {
                true
            } else {
                let mut cfg = this.update(cx, |app, _| app.config.clone());
                let uuid_bg = uuid.clone();
                cx.background_executor()
                    .spawn(async move { auth::auth_remove_mojang_account(&mut cfg, &uuid_bg) })
                    .await
            };
            let _ = this.update(cx, |app, cx| {
                if remove_ok {
                    app.config.remove_auth_account(&uuid);
                } else {
                    log::error!("Error while removing account: invalidate failed.");
                }
                app.save_config();
                app.overlay = None;
                if is_last {
                    app.switch_view(View::LoginOptions, cx);
                    app.login_cancel_target = None;
                    app.news_open = false;
                    app.settings_tab = SettingsTab::Account;
                } else {
                    app.settings_tab = SettingsTab::Account;
                    if app.selected_account().is_some() {
                        app.validate_selected_account(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // -----------------------------------------------------------------
    // Launch pipeline
    // -----------------------------------------------------------------

    pub fn begin_launch(&mut self, cx: &mut Context<Self>) {
        if matches!(self.launch, LaunchState::Running { .. } | LaunchState::Busy { .. }) {
            log::info!("Ignoring launch request: the game is already running or launching.");
            return;
        }
        let Some(server) = self.current_server() else {
            return;
        };
        if self.selected_account().is_none() {
            log::error!("You must be logged into an account.");
            return;
        }
        log::info!("Launching game..");
        let sid = server.raw.id.clone();
        let jexe = self
            .config
            .java_config(&sid)
            .and_then(|j| j.executable.clone());
        match jexe {
            None => self.system_scan(server, true, cx),
            Some(jexe) => {
                self.set_busy(&lang::js("landing.launch.pleaseWait", &[]), 0);
                cx.notify();
                let supported = server.effective_java.supported.clone();
                let this = cx.entity();
                let server2 = server.clone();
                cx.spawn(async move |_weak, cx| {
                    let valid = cx
                        .background_executor()
                        .spawn(async move {
                            java::validate_selected_jvm(std::path::Path::new(&jexe), &supported)
                                .is_some()
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        if valid {
                            app.dl_async(cx);
                        } else {
                            app.system_scan(server2, true, cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    pub fn system_scan(
        &mut self,
        server: helios_core::distro::HeliosServer,
        launch_after: bool,
        cx: &mut Context<Self>,
    ) {
        self.set_busy(&lang::js("landing.systemScan.checking", &[]), 0);
        cx.notify();
        let data_dir = self.config.data_directory();
        let supported = server.effective_java.supported.clone();
        let major = server.effective_java.suggested_major;
        let distribution = Some(server.effective_java.distribution.clone());
        let sid = server.raw.id.clone();
        let this = cx.entity();
        let server2 = server.clone();
        cx.spawn(async move |_weak, cx| {
            let supported_bg = supported.clone();
            let found = cx
                .background_executor()
                .spawn(async move { java::discover_best_jvm(&data_dir, &supported_bg) })
                .await;
            let _ = this.update(cx, |app, cx| {
                match found {
                    Some(details) => {
                        let exec = java::java_exec_from_root(&details.path);
                        let exec_str = exec.to_string_lossy().into_owned();
                        if let Some(jc) = app.config.java_config_mut(&sid) {
                            jc.executable = Some(exec_str.clone());
                        }
                        app.save_config();
                        app.settings.exec_details_ok = Some(true);
                        app.settings.exec_details_text = lang::js(
                            "settings.java.selectedJava",
                            &[("version", &details.semver_str), ("vendor", &details.vendor)],
                        );
                        if launch_after {
                            app.dl_async(cx);
                        } else {
                            app.launch_idle();
                        }
                    }
                    None => {
                        app.launch_idle();
                        let title = lang::js("landing.systemScan.noCompatibleJava", &[]);
                        let major_s = major.to_string();
                        let desc = lang::js("landing.systemScan.installJavaMessage", &[("major", &major_s)]);
                        let ack = lang::js("landing.systemScan.installJava", &[]);
                        let dismiss = lang::js("landing.systemScan.installJavaManually", &[]);
                        app.show_alert(
                            title,
                            desc,
                            ack,
                            OverlayCmd::InstallJava {
                                major,
                                distribution: distribution.clone(),
                                supported: supported.clone(),
                                launch_after,
                            },
                            Some((
                                dismiss,
                                OverlayCmd::JavaGoBack {
                                    major,
                                    supported: supported.clone(),
                                    launch_after,
                                },
                            )),
                        );
                    }
                }
                cx.notify();
            });
            let _ = server2;
        })
        .detach();
    }

    pub fn install_java(
        &mut self,
        major: u32,
        distribution: Option<String>,
        launch_after: bool,
        cx: &mut Context<Self>,
    ) {
        self.overlay = None;
        self.set_busy(&lang::js("landing.systemScan.javaDownloadPrepare", &[]), 0);
        cx.notify();
        let data_dir = self.config.data_directory();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let data2 = data_dir.clone();
            let asset = cx
                .background_executor()
                .spawn(async move { java::latest_open_jdk(major, &data2, distribution.as_deref()) })
                .await;
            let Some(asset) = asset else {
                let _ = this.update(cx, |app, cx| {
                    app.show_launch_failure(
                        lang::js("landing.systemScan.javaDownloadFailureTitle", &[]),
                        lang::js("landing.systemScan.javaDownloadFailureText", &[]),
                    );
                    cx.notify();
                });
                return;
            };
            let (tx, rx) = std::sync::mpsc::channel::<DevMsg>();
            let tx2 = Mutex::new(tx.clone());
            cx.background_executor()
                .spawn(async move {
                    let res = (|| -> Result<String, String> {
                        let path = asset.path.clone();
                        let size = asset.size;
                        let dl = download_file(
                            &asset.url,
                            &path,
                            Some(&|received: u64, total: u64| {
                                let tot = if total > 0 { total } else { size.max(1) };
                                let pct = ((received as f64 / tot as f64) * 100.0).min(100.0) as u32;
                                if let Ok(g) = tx2.lock() {
                                    let _ = g.send(DevMsg::P(pct));
                                }
                            }),
                        )
                        .map_err(|e| e.to_string())?;
                        if dl != asset.size && !util::validate_local_file(&path, asset.algo, Some(&asset.hash)) {
                            return Err(lang::js("landing.downloadJava.javaDownloadCorruptedError", &[]));
                        }
                        let _ = tx2.lock().map(|g| g.send(DevMsg::P(100)));
                        let new_exec = java::extract_jdk(&path).map_err(|e| e.to_string())?;
                        Ok(new_exec)
                    })();
                    let _ = tx.send(DevMsg::Done(res));
                })
                .detach();

            // Foreground poll loop for download/extract progress.
            loop {
                let mut finished: Option<Result<String, String>> = None;
                while let Ok(msg) = rx.try_recv() {
                    match msg {
                        DevMsg::P(p) => {
                            let _ = this.update(cx, |app, cx| {
                                app.set_launch_percent(p);
                                cx.notify();
                            });
                        }
                        DevMsg::Done(res) => {
                            finished = Some(res);
                            break;
                        }
                    }
                }
                if let Some(res) = finished {
                    let _ = this.update(cx, |app, cx| {
                        match res {
                            Ok(new_exec) => {
                                if let Some(sid) = app.config.selected_server.clone() {
                                    if let Some(jc) = app.config.java_config_mut(&sid) {
                                        jc.executable = Some(new_exec.clone());
                                    }
                                }
                                app.save_config();
                                app.set_launch_detail(&lang::js("landing.downloadJava.javaInstalled", &[]));
                                if launch_after {
                                    if let Some(server) = app.current_server() {
                                        app.system_scan(server, true, cx);
                                    } else {
                                        app.launch_idle();
                                    }
                                } else {
                                    app.launch_idle();
                                }
                            }
                            Err(e) => {
                                log::error!("Error during Java download: {}", e);
                                app.show_launch_failure(
                                    lang::js("landing.systemScan.javaDownloadFailureTitle", &[]),
                                    lang::js("landing.systemScan.javaDownloadFailureText", &[]),
                                );
                            }
                        }
                        cx.notify();
                    });
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(60)).await;
            }
        })
        .detach();
    }

    pub fn dl_async(&mut self, cx: &mut Context<Self>) {
        self.set_busy(&lang::js("landing.dlAsync.loadingServerInfo", &[]), 0);
        cx.notify();
        let api = self.distro_api.clone();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { api.refresh_or_fallback() })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(distro) => {
                        let data_dir = app.config.data_directory();
                        app.distro_api
                            .set_dirs(&paths::common_dir(&data_dir), &paths::instance_dir(&data_dir));
                        app.distro = Some(distro.clone());
                        let removed = mods::prune_shadow_dropins(&distro, &paths::instance_dir(&data_dir));
                        if removed > 0 {
                            log::info!("Removed {} stale drop-in mod(s) now managed by the distribution.", removed);
                        }
                        let selected_ok = app
                            .config
                            .selected_server
                            .as_ref()
                            .map(|id| distro.server_by_id(id).is_some())
                            .unwrap_or(false);
                        if !selected_ok {
                            if let Some(main) = distro.main_server() {
                                app.config.selected_server = Some(main.raw.id.clone());
                            }
                        }
                        mods::sync_mod_configurations(&distro, &mut app.config);
                        for serv in &distro.servers {
                            app.config.ensure_java_config(
                                &serv.raw.id,
                                &serv.effective_java.as_props(),
                                serv.raw.java_options.as_ref().and_then(|j| j.ram.as_ref()),
                            );
                        }
                        app.save_config();
                        app.set_busy(&lang::js("landing.dlAsync.pleaseWait", &[]), 0);
                        app.dl_validate(cx);
                    }
                    Err(e) => {
                        log::error!("Unable to refresh distribution index: {}", e);
                        app.show_launch_failure(
                            lang::js("landing.dlAsync.fatalError", &[]),
                            lang::js("landing.dlAsync.unableToLoadDistributionIndex", &[]),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn dl_validate(&mut self, cx: &mut Context<Self>) {
        let Some(distro) = self.distro.clone() else {
            self.launch_idle();
            return;
        };
        let Some(server) = self.current_server() else {
            self.launch_idle();
            return;
        };
        if self.selected_account().is_none() {
            log::error!("You must be logged into an account.");
            self.launch_idle();
            return;
        }
        self.set_launch_detail(&lang::js("landing.dlAsync.validatingFileIntegrity", &[]));
        self.set_launch_percent(0);
        cx.notify();
        let common = self.config.common_directory();
        let instance = self.config.instance_directory();
        let sid = server.raw.id.clone();
        let leve = self.config.graphics_mode == GraphicsMode::Leve;
        spawn_progress(
            cx,
            move |cb| -> Result<Vec<Asset>, String> {
                let progress_cb = |p: u32| cb(p);
                launch::validate_game_files(&common, &instance, &distro, &sid, leve, &progress_cb)
                    .map_err(|e| e.to_string())
            },
            |app, p| app.set_launch_percent(p),
            |app, res, cx| match res {
                Ok(assets) if assets.is_empty() => {
                    log::info!("No invalid files, skipping download.");
                    app.set_launch_percent(100);
                    app.dl_prepare(cx);
                }
                Ok(assets) => {
                    log::info!("Downloading {} invalid files.", assets.len());
                    app.dl_download(assets, cx);
                }
                Err(e) => {
                    log::error!("Error during file validation: {}", e);
                    app.show_launch_failure(
                        lang::js("landing.dlAsync.errorDuringFileVerificationTitle", &[]),
                        e,
                    );
                }
            },
        );
    }

    pub fn dl_download(&mut self, assets: Vec<Asset>, cx: &mut Context<Self>) {
        self.set_launch_detail(&lang::js("landing.dlAsync.downloadingFiles", &[]));
        self.set_launch_percent(0);
        cx.notify();
        spawn_progress(
            cx,
            move |cb| -> Result<(), String> {
                let progress_cb = |received: u64, total: u64, _done: usize| {
                    let pct = if total > 0 {
                        ((received as f64 / total as f64) * 100.0).min(100.0) as u32
                    } else {
                        100
                    };
                    cb(pct);
                };
                download_assets(&assets, &progress_cb)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            },
            |app, p| {
                app.set_launch_percent(p);
            },
            |app, res, cx| match res {
                Ok(_) => {
                    app.set_launch_percent(100);
                    app.dl_prepare(cx);
                }
                Err(e) => {
                    log::error!("Error during file download: {}", e);
                    app.show_launch_failure(
                        lang::js("landing.dlAsync.errorDuringFileDownloadTitle", &[]),
                        e,
                    );
                }
            },
        );
    }

    pub fn dl_prepare(&mut self, cx: &mut Context<Self>) {
        self.set_launch_detail(&lang::js("landing.dlAsync.preparingToLaunch", &[]));
        cx.notify();
        let Some(distro) = self.distro.clone() else {
            self.launch_idle();
            return;
        };
        let Some(server) = self.current_server() else {
            self.launch_idle();
            return;
        };
        let config_snapshot = self.config.clone();
        let common = self.config.common_directory();
        let instance = self.config.instance_directory();
        let sid = server.raw.id.clone();
        let mc = server.raw.minecraft_version.clone();
        let acc_name = config_snapshot
            .selected_account_obj()
            .map(|a| a.display_name.clone())
            .unwrap_or_default();
        let presence_cfg = build_discord_config(&distro, &server, &acc_name);
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let vanilla = mojang::get_version_json(&common, &mc).map_err(|e| e.to_string())?;
                    let mod_manifest =
                        launch::load_mod_loader_version_json(&common, &distro, &server)
                            .map_err(|e| e.to_string())?;
                    let acc = config_snapshot
                        .selected_account_obj()
                        .cloned()
                        .ok_or_else(|| "No account selected".to_string())?;
                    let jc = config_snapshot.java_config(&sid).cloned().unwrap_or_default();
                    let java_exec = jc
                        .executable
                        .clone()
                        .ok_or_else(|| "No Java executable selected.".to_string())?;
                    let mod_cfg = config_snapshot
                        .get_mod_configuration(&sid)
                        .cloned()
                        .unwrap_or_default();
                    let inputs = LaunchInputs {
                        common_dir: &common,
                        instance_dir: &instance,
                        server: &server,
                        vanilla: &vanilla,
                        mod_manifest: &mod_manifest,
                        account: &acc,
                        game: &config_snapshot.settings.game,
                        mod_cfg: &mod_cfg,
                        graphics_mode: config_snapshot.graphics_mode,
                        java_exec: &java_exec,
                        min_ram: &jc.min_ram,
                        max_ram: &jc.max_ram,
                        jvm_options: &jc.jvm_options,
                        launcher_version: LAUNCHER_VERSION,
                    };
                    let plan = launch::build_launch_plan(&inputs).map_err(|e| e.to_string())?;
                    launch::preflight_jvm(&plan).map_err(|m| format!("JVM_ERR:{}", m))?;
                    Ok::<LaunchPlan, String>(plan)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Err(e) => {
                        log::error!("Error during launch preparation: {}", e);
                        let desc = if let Some(m) = e.strip_prefix("JVM_ERR:") {
                            format!(
                                "The Java Virtual Machine could not start:<br><br>{}",
                                html_escape::encode_text(m)
                            )
                        } else {
                            lang::js("landing.dlAsync.checkConsoleForDetails", &[])
                        };
                        app.show_launch_failure(
                            lang::js("landing.dlAsync.errorDuringLaunchTitle", &[]),
                            desc,
                        );
                    }
                    Ok(plan) => {
                        app.set_launch_detail(&lang::js("landing.dlAsync.launchingGame", &[]));
                        cx.notify();
                        let detached = app.config.settings.game.launch_detached;
                        match launch::spawn_game(&plan, detached) {
                            Ok(mut child) => {
                                let pid = child.id();
                                log::info!("Game process started (pid {})", pid);
                                app.set_launch_detail(&lang::js("landing.dlAsync.doneEnjoyServer", &[]));
                                // Native Discord Rich Presence: a detached helper process
                                // keeps the activity while the game runs, even after the
                                // launcher is closed; it clears and exits with the game.
                                if let Some(cfg) = &presence_cfg {
                                    if discord::spawn_presence_daemon(pid, cfg) {
                                        log::info!("Discord Rich Presence helper started (game pid {}).", pid);
                                    }
                                }
                                // The pid file lets a reopened launcher restore the RUNNING
                                // state and refuse to launch a second game instance.
                                let pid_file = plan.cwd.join("arkamonbr-game.pid");
                                let _ = std::fs::write(&pid_file, pid.to_string());
                                let alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
                                let alive_w = alive.clone();
                                let (exit_tx, exit_rx) = std::sync::mpsc::channel::<()>();
                                // Watch the game on a plain thread so exit detection works
                                // for detached processes too, cleaning temp natives and the
                                // pid file as soon as the game closes (the presence helper
                                // watches the game pid itself).
                                let plan_for_watch = plan.clone();
                                let pid_file_w = pid_file.clone();
                                std::thread::spawn(move || {
                                    let _ = child.wait();
                                    alive_w.store(false, std::sync::atomic::Ordering::SeqCst);
                                    let _ = std::fs::remove_file(&pid_file_w);
                                    launch::cleanup_plan_temp(&plan_for_watch);
                                    let _ = exit_tx.send(());
                                });
                                let this2 = cx.entity();
                                cx.spawn(async move |_weak, cx| {
                                    // Show "Done. Enjoy the server!" for 5 s, then switch to
                                    // RUNNING (kept until the game process exits).
                                    cx.background_executor().timer(Duration::from_secs(5)).await;
                                    let still_alive = alive.load(std::sync::atomic::Ordering::SeqCst);
                                    let _ = this2.update(cx, |app, cx| {
                                        if still_alive {
                                            app.launch = LaunchState::Running { pid };
                                        } else {
                                            app.launch_idle();
                                        }
                                        cx.notify();
                                    });
                                    if still_alive {
                                        cx.background_executor()
                                            .spawn(async move {
                                                let _ = exit_rx.recv();
                                            })
                                            .await;
                                        let _ = this2.update(cx, |app, cx| {
                                            if matches!(app.launch, LaunchState::Running { .. }) {
                                                app.launch_idle();
                                            }
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                            }
                            Err(e) => {
                                let msg = e.to_string();
                                log::error!("Error during launch: {}", msg);
                                let desc = lang::js("landing.dlAsync.checkConsoleForDetails", &[]);
                                app.show_launch_failure(
                                    lang::js("landing.dlAsync.errorDuringLaunchTitle", &[]),
                                    desc,
                                );
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
fn clean_discord_field(s: &str) -> String {
    let t = s.trim();
    if t.starts_with('<') {
        String::new()
    } else {
        t.to_string()
    }
}

/// Builds the Rich Presence payload from the distribution's discord block and
/// the selected server's discord metadata. Placeholder values from the sample
/// distribution ("<FILL IN ...>") are treated as absent.
fn build_discord_config(distro: &HeliosDistribution, server: &HeliosServer, account_name: &str) -> Option<DiscordConfig> {
    let d = distro.raw.discord.as_ref()?;
    let client_id = clean_discord_field(&d.client_id);
    if client_id.is_empty() {
        return None;
    }
    let sd = server.raw.discord.as_ref();
    let large_image_key = sd
        .map(|s| clean_discord_field(&s.large_image_key))
        .filter(|s| !s.is_empty())
        .or_else(|| sd.map(|s| clean_discord_field(&s.short_id)).filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let large_image_text = sd
        .map(|s| clean_discord_field(&s.large_image_text))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| server.raw.name.clone());
    Some(DiscordConfig {
        client_id,
        small_image_key: clean_discord_field(&d.small_image_key),
        small_image_text: clean_discord_field(&d.small_image_text),
        large_image_key,
        large_image_text,
        state: account_name.to_string(),
        initial_details: format!("Playing {}", server.raw.name),
    })
}
