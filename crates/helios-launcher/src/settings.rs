use std::time::Duration;

use gpui::{
    AnyElement, App, Context, FontWeight, IntoElement, MouseButton, ObjectFit, SharedString,
    Window, div, img, prelude::*, px, relative, rgba, svg,
};
use helios_core::config::{
    available_memory_gb, gb_to_ram_label, get_absolute_max_ram, get_absolute_min_ram, ram_to_gb,
    total_memory_gb,
};
use helios_core::lang;
use helios_core::mods::{self, ModUiEntry};
use helios_core::util::LAUNCHER_VERSION;

use crate::app::{
    LauncherApp, Overlay, OverlayCmd, SettingsTab, UpdateStatus, View,
};
use crate::input::TextInput;
use crate::rich;
use crate::theme::{FONT_MEDIUM, a, c, wa};

const SLIDER_W: f64 = 300.0;

fn html_lines(text: &str) -> Vec<String> {
    let items = rich::parse_html(text);
    let plain = rich::plain_text(&items);
    plain
        .split('\n')
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn tab_header(title: &str, desc: &str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .mb(px(20.))
        .child(
            div()
                .font_family(FONT_MEDIUM)
                .text_size(px(20.))
                .child(title.to_string()),
        )
        .child(div().text_size(px(12.)).child(desc.to_string()))
}

impl LauncherApp {
    pub fn goto_settings(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.save_settings_values(cx);
        self.settings_tab = tab;
        self.refresh_mods_tab(cx);
        self.populate_java_details(cx);
        self.refresh_mods_tab(cx);
        if tab == SettingsTab::Instances {
            self.refresh_instances(cx);
        }
        cx.notify();
    }

    pub fn leave_settings(&mut self, cx: &mut Context<Self>) {
        self.save_settings_values(cx);
        self.switch_view(View::Landing, cx);
        self.refresh_mods_tab(cx);
        self.refresh_server_status(cx);
        cx.notify();
    }

    pub fn apply_ram_value(&mut self, is_max: bool, value: f64) {
        let Some(server) = self.current_server() else {
            return;
        };
        let ram = server
            .raw
            .java_options
            .as_ref()
            .and_then(|j| j.ram.as_ref());
        let min_bound = get_absolute_min_ram(ram).min(0.5);
        let max_bound = get_absolute_max_ram(ram);
        let v = value.clamp(min_bound, max_bound);
        let label = gb_to_ram_label(v);
        let Some(jc) = self.config.java_config_mut(&server.raw.id) else {
            return;
        };
        if is_max {
            jc.max_ram = label;
        } else {
            jc.min_ram = label;
        }
        let cur_min = ram_to_gb(&jc.min_ram);
        let cur_max = ram_to_gb(&jc.max_ram);
        if cur_max < cur_min {
            if is_max {
                jc.max_ram = jc.min_ram.clone();
            } else {
                jc.min_ram = jc.max_ram.clone();
            }
        }
        self.save_config();
    }

    pub fn render_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let nav_item = |label: String, tab: SettingsTab, this: gpui::Entity<LauncherApp>, cx_tab: SettingsTab| {
            let selected = cx_tab == tab;
            div()
                .id(format!("nav-{:?}", tab))
                .my(px(5.))
                .px(px(20.))
                .text_size(px(13.))
                .cursor_pointer()
                .text_color(if selected { gpui::white() } else { c(0x9a9a9a) })
                .when(!selected, |d| d.hover(|s| s.text_color(c(0xc1c1c1))))
                .on_click(move |_, _, cx| {
                    if selected {
                        return;
                    }
                    this.update(cx, |app, cx| app.goto_settings(tab, cx));
                })
                .child(label)
        };
        let tab_now = self.settings_tab;
        let nav_labels = [
            (SettingsTab::Account, lang::ejs("settings.navAccount", &[])),
            (SettingsTab::Minecraft, lang::ejs("settings.navMinecraft", &[])),
            (SettingsTab::Mods, lang::ejs("settings.navMods", &[])),
            (SettingsTab::Java, lang::ejs("settings.navJava", &[])),
            (SettingsTab::Launcher, lang::ejs("settings.navLauncher", &[])),
            (SettingsTab::Instances, lang::ejs("settings.navInstances", &[])),
            (SettingsTab::About, lang::ejs("settings.navAbout", &[])),
            (SettingsTab::Updates, lang::ejs("settings.navUpdates", &[])),
        ];
        let mut nav_col = div().relative().h_full().flex().flex_col();
        for (tab, label) in nav_labels {
            if tab == SettingsTab::About {
                nav_col = nav_col.child(div().h(px(25.)));
            }
            nav_col = nav_col.child(nav_item(label, tab, this.clone(), tab_now));
        }
        let save_disabled = self.settings_save_disabled();
        let this_done = this.clone();
        nav_col = nav_col.child(
            div()
                .absolute()
                .top(px(315.))
                .left_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(1.))
                        .w(px(140.))
                        .bg(a(0x7e7e7e, 0.57))
                        .mb(px(25.)),
                )
                .child(
                    div()
                        .id("nav-done")
                        .my(px(5.))
                        .px(px(20.))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .when(save_disabled, |d| d.text_color(wa(0.75)))
                        .when(!save_disabled, |d| {
                            d.hover(|s| s.opacity(0.85)).on_click(move |_, _, cx| {
                                this_done.update(cx, |app, cx| app.leave_settings(cx));
                            })
                        })
                        .child(lang::ejs("settings.navDone", &[])),
                ),
        );

        let left = div()
            .h_full()
            .w(relative(0.25))
            .pt(relative(0.04))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(relative(0.15))
                    .flex()
                    .justify_center()
                    .child(div().text_size(px(20.)).child(lang::ejs("settings.navHeaderText", &[]))),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .child(nav_col),
            );

        let tab_content: AnyElement = match self.settings_tab {
            SettingsTab::Account => self.render_tab_account(cx),
            SettingsTab::Minecraft => self.render_tab_minecraft(cx),
            SettingsTab::Mods => self.render_tab_mods(cx),
            SettingsTab::Java => self.render_tab_java(cx),
            SettingsTab::Launcher => self.render_tab_launcher(cx),
            SettingsTab::Instances => self.render_tab_instances(cx),
            SettingsTab::About => self.render_tab_about(cx),
            SettingsTab::Updates => self.render_tab_updates(cx),
        };

        let right = div()
            .w(relative(0.75))
            .h_full()
            .child(
                div()
                    .id("settings-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .pt(px(28.))
                    .pb(px(110.))
                    .flex()
                    .flex_col()
                    .child(tab_content),
            );

        div()
            .id("settings")
            .size_full()
            .flex()
            .bg(rgba(0x00000080))
            .child(left)
            .child(right)
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Account tab
    // -----------------------------------------------------------------

    fn render_account_card(
        &self,
        idx: usize,
        acc: &helios_core::config::AuthAccount,
        selected_uuid: &str,
        this: &gpui::Entity<LauncherApp>,
    ) -> AnyElement {
        let is_selected = acc.uuid == selected_uuid;
        let group = format!("acccard{}", idx);
        let this_sel = this.clone();
        let this_out = this.clone();
        let uuid_sel = acc.uuid.clone();
        let uuid_out = acc.uuid.clone();
        let skin = format!("https://mc-heads.net/body/{}/60", acc.uuid);
        div()
            .id(SharedString::from(format!("acccard-{}", idx)))
            .group(group.clone())
            .flex()
            .w_full()
            .mb(px(10.))
            .bg(rgba(0x00000040))
            .border_1()
            .border_color(a(0x7e7e7e, 0.57))
            .rounded(px(3.))
            .child(
                div().pl(px(20.)).pr(px(5.)).py(px(5.)).child(
                    img(skin)
                        .h(px(115.))
                        .w(px(48.))
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .justify_center()
                            .ml(px(20.))
                            .flex_1()
                            .my(px(10.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .mb(px(16.))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_family(FONT_MEDIUM)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(0x9a9a9a))
                                            .child(lang::js("settings.authAccountPopulate.username", &[])),
                                    )
                                    .child(div().text_size(px(14.)).child(acc.display_name.clone())),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_family(FONT_MEDIUM)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(0x9a9a9a))
                                            .child(lang::js("settings.authAccountPopulate.uuid", &[])),
                                    )
                                    .child(div().text_size(px(14.)).child(acc.uuid.clone())),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .items_end()
                            .p(px(10.))
                            .child(
                                div()
                                    .id(SharedString::from(format!("acc-sel-{}", idx)))
                                    .font_family(FONT_MEDIUM)
                                    .text_size(px(12.))
                                    .when(is_selected, |d| {
                                        d.child(lang::js("settings.authAccountPopulate.selectedAccount", &[]))
                                    })
                                    .when(!is_selected, |d| {
                                        d.opacity(0.0)
                                            .group_hover(group.clone(), |s| s.opacity(1.0))
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.85))
                                            .on_click(move |_, _, cx| {
                                                let u = uuid_sel.clone();
                                                this_sel.update(cx, |app, cx| {
                                                    app.confirm_account_selection(
                                                        u,
                                                        crate::app::AccountAfterSelect::Validate,
                                                        cx,
                                                    );
                                                });
                                            })
                                            .child(lang::js("settings.authAccountPopulate.selectAccount", &[]))
                                    }),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("acc-out-{}", idx)))
                                    .px(px(8.))
                                    .py(px(3.))
                                    .border_1()
                                    .border_color(c(0xf13737))
                                    .text_color(c(0xf13737))
                                    .rounded(px(3.))
                                    .font_family(FONT_MEDIUM)
                                    .text_size(px(12.))
                                    .opacity(0.0)
                                    .group_hover(group.clone(), |s| s.opacity(1.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xf1373740)))
                                    .on_click(move |_, _, cx| {
                                        let u = uuid_out.clone();
                                        this_out.update(cx, |app, cx| app.request_logout(u, cx));
                                    })
                                    .child(lang::js("settings.authAccountPopulate.logout", &[])),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_tab_account(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let selected_uuid = self.config.selected_account.clone().unwrap_or_default();
        let accounts: Vec<_> = self.config.authentication_database.values().cloned().collect();
        let ms_accounts: Vec<_> = accounts.iter().filter(|a| a.is_microsoft()).cloned().collect();
        let offline_accounts: Vec<_> = accounts
            .iter()
            .filter(|a| !a.is_microsoft())
            .cloned()
            .collect();

        let this_add_ms = this.clone();
        let this_add_offline = this.clone();

        let mut ms_list = div().flex().flex_col().w_full().mb(px(25.));
        for (i, acc) in ms_accounts.iter().enumerate() {
            ms_list = ms_list.child(self.render_account_card(i, acc, &selected_uuid, &this));
        }
        let mut offline_list = div().flex().flex_col().w_full().mb(px(10.));
        for (i, acc) in offline_accounts.iter().enumerate() {
            offline_list = offline_list.child(self.render_account_card(200 + i, acc, &selected_uuid, &this));
        }

        div()
            .flex()
            .flex_col()
            .w_full()
            .child(tab_header(
                &lang::ejs("settings.tabAccountHeaderText", &[]),
                &lang::ejs("settings.tabAccountHeaderDesc", &[]),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .w_full()
                            .py(px(10.))
                            .mb(px(30.))
                            .border_b_1()
                            .border_color(rgba(0xffffff85))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .child(crate::theme::microsoft_logo(22.))
                                    .child(div().text_size(px(13.)).child(lang::ejs("settings.microsoftAccount", &[]))),
                            )
                            .child(
                                div()
                                    .id("add-ms-account")
                                    .cursor_pointer()
                                    .py(px(2.))
                                    .hover(|s| s.opacity(0.8))
                                    .on_click(move |_, _, cx| {
                                        this_add_ms.update(cx, |app, cx| app.start_ms_login(cx));
                                    })
                                    .child(lang::ejs("settings.addMicrosoftAccount", &[])),
                            ),
                    )
                    .child(ms_list),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .w_full()
                            .py(px(10.))
                            .mb(px(30.))
                            .border_b_1()
                            .border_color(rgba(0xffffff85))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_none()
                                            .items_center()
                                            .justify_center()
                                            .w(px(22.))
                                            .h(px(22.))
                                            .mr(px(6.))
                                            .child(img("assets/images/icons/png/profile.png").size(px(18.))),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .child(lang::ejs("settings.offlineAccount", &[])),
                                    ),
                            )
                            .child(
                                div()
                                    .id("add-offline-account")
                                    .cursor_pointer()
                                    .py(px(2.))
                                    .hover(|s| s.opacity(0.8))
                                    .on_click(move |_, _, cx| {
                                        this_add_offline.update(cx, |app, cx| {
                                            app.offline_error = false;
                                            app.login_cancel_target = Some(View::Settings);
                                            app.switch_view(View::LoginOffline, cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(lang::ejs("settings.addOfflineAccount", &[])),
                            ),
                    )
                    .child(offline_list),
            )
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Minecraft tab
    // -----------------------------------------------------------------

    fn render_tab_minecraft(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let w_invalid = self.settings.width_invalid;
        let h_invalid = self.settings.height_invalid;
        let this_w = this.clone();
        let this_h = this.clone();

        let num_box = |input: gpui::Entity<TextInput>,
                       invalid: bool,
                       this: gpui::Entity<LauncherApp>| {
            let input_click = input.clone();
            div()
                .id(if invalid { "num-invalid" } else { "num-valid" })
                .w(px(88.))
                .h(px(32.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(px(3.))
                .border_1()
                .border_color(if invalid { c(0xff1b0c) } else { a(0x7e7e7e, 0.57) })
                .bg(if invalid { rgba(0xec000040) } else { rgba(0x00000040) })
                .text_color(if invalid { c(0xff1b0c) } else { gpui::white() })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    this.update(cx, |_app, inner| {
                        input_click.update(inner, |inp, icx| inp.focus(window, icx));
                    });
                })
                .child(input)
        };

        let width_box = num_box(self.width_input.clone(), w_invalid, this_w);
        let height_box = num_box(self.height_input.clone(), h_invalid, this_h);

        let mut col = div()
            .flex()
            .flex_col()
            .w_full()
            .child(tab_header(
                &lang::ejs("settings.minecraftTabHeaderText", &[]),
                &lang::ejs("settings.minecraftTabHeaderDesc", &[]),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .pb(px(20.))
                    .mb(px(20.))
                    .border_b_1()
                    .border_color(wa(0.5))
                    .child(
                        div()
                            .font_family(FONT_MEDIUM)
                            .text_size(px(14.))
                            .child(lang::ejs("settings.gameResolutionTitle", &[])),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .pt(px(10.))
                            .child(width_box)
                            .child(div().px(px(15.)).text_color(c(0x808080)).child("✖"))
                            .child(height_box),
                    ),
            );

        // Toggles
        let rows: [(&str, &str, Option<&str>, fn(&mut LauncherApp)); 3] = [
            ("fullscreen", "settings.launchFullscreenTitle", None, |app| {
                app.config.settings.game.fullscreen = !app.config.settings.game.fullscreen;
            }),
            ("autoconnect", "settings.autoConnectTitle", None, |app| {
                app.config.settings.game.auto_connect = !app.config.settings.game.auto_connect;
            }),
            ("detached", "settings.launchDetachedTitle", Some("settings.launchDetachedDesc"), |app| {
                app.config.settings.game.launch_detached = !app.config.settings.game.launch_detached;
            }),
        ];
        for (idx, (id, title_key, desc_key, toggle_fn)) in rows.iter().enumerate() {
            let checked = match *id {
                "fullscreen" => self.config.settings.game.fullscreen,
                "autoconnect" => self.config.settings.game.auto_connect,
                _ => self.config.settings.game.launch_detached,
            };
            let this_row = this.clone();
            let toggle_fn = *toggle_fn;
            col = col.child(
                div()
                    .id(SharedString::from(format!("mc-toggle-{}", idx)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .w(relative(0.75))
                    .py(px(20.))
                    .border_b_1()
                    .border_color(wa(0.5))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        this_row.update(cx, |app, cx| {
                            toggle_fn(app);
                            app.save_config();
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(
                                div()
                                    .font_family(FONT_MEDIUM)
                                    .text_size(px(14.))
                                    .child(lang::ejs(title_key, &[])),
                            )
                            .when_some(desc_key.map(|k| lang::ejs(k, &[])), |d, desc| {
                                d.child(div().mt(px(5.)).text_size(px(12.)).child(desc))
                            }),
                    )
                    .child(crate::theme::toggle_switch(checked, false)),
            );
        }
        col.into_any_element()
    }

    // -----------------------------------------------------------------
    // Server bar + Mods tab
    // -----------------------------------------------------------------

    fn render_server_bar(&self, group: &'static str, this: &gpui::Entity<LauncherApp>) -> AnyElement {
        let Some(server) = self.current_server() else {
            return div().into_any_element();
        };
        let this_switch = this.clone();
        let selected = self
            .config
            .selected_server
            .clone()
            .or_else(|| self.distro.as_ref().and_then(|d| d.main_server().map(|s| s.raw.id.clone())))
            .unwrap_or_default();
        div()
            .id(SharedString::from(format!("servbar-{}", group)))
            .group(group)
            .flex()
            .items_center()
            .justify_between()
            .w(relative(0.75))
            .bg(rgba(0x00000040))
            .rounded(px(3.))
            .my(px(15.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_start()
                    .py(px(12.))
                    .child(
                        div()
                            .mx(px(10.))
                            .ml(px(5.))
                            .size(px(50.))
                            .border_1()
                            .border_color(gpui::white())
                            .overflow_hidden()
                            .child(
                                img(server.raw.icon.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Cover),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .justify_between()
                            .h(px(50.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(server.raw.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(server.raw.description.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .h(px(12.))
                                            .px(px(3.))
                                            .rounded(px(2.))
                                            .bg(rgba(0x1f8c0bcc))
                                            .text_size(px(10.))
                                            .child(server.raw.minecraft_version.clone()),
                                    )
                                    .child(
                                        div()
                                            .px(px(5.))
                                            .text_size(px(10.))
                                            .text_color(c(0x969696))
                                            .child(server.raw.version.clone()),
                                    )
                                    .when(server.raw.main_server, |d| {
                                        d.child(
                                            div()
                                                .ml(px(4.))
                                                .child(img("assets/images/icons/png/star.png").size(px(20.))),
                                        )
                                    }),
                            ),
                    ),
            )
            .child(
                div().p(px(15.)).child(
                    div()
                        .id(SharedString::from(format!("switch-srv-{}", group)))
                        .px(px(8.))
                        .py(px(3.))
                        .border_1()
                        .border_color(gpui::white())
                        .rounded(px(3.))
                        .font_family(FONT_MEDIUM)
                        .text_size(px(12.))
                        .opacity(0.0)
                        .group_hover(group, |s| s.opacity(1.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff40)))
                        .on_click(move |_, _, cx| {
                            this_switch.update(cx, |app, cx| {
                                app.overlay = Some(Overlay::ServerSelect { selected: selected.clone() });
                                cx.notify();
                            });
                        })
                        .child(lang::ejs("settings.switchServerButton", &[])),
                ),
            )
            .into_any_element()
    }

    fn render_mod_entries(
        &self,
        entries: &[ModUiEntry],
        depth: usize,
        parent_enabled: bool,
        server_id: &str,
        this: &gpui::Entity<LauncherApp>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for (idx, entry) in entries.iter().enumerate() {
            let enabled = entry.enabled && parent_enabled;
            let this_toggle = this.clone();
            let server_id_owned = server_id.to_string();
            let path = entry.path.clone();
            let entry_required = entry.required;
            let group = format!("modrow-{}-{}-{}", depth, idx, entry.key.replace(':', "_"));
            let row_id = SharedString::from(format!("modrow-{}-{}-{}", depth, idx, entry.key));
            let mut block = div().id(row_id).group(group.clone()).flex().flex_col();
            let content_row = div()
                .flex()
                .items_center()
                .justify_between()
                .when(enabled, |d| d.opacity(1.0))
                .when(!enabled, |d| d.opacity(0.6))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .size(px(7.))
                                .rounded(px(50.))
                                .mr(px(15.))
                                .bg(if enabled { c(0xa5c325) } else { c(0xc32625) }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_size(px(12.)).child(entry.name.clone()))
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .text_color(c(0x9a9a9a))
                                        .child(format!("v{}", entry.version)),
                                ),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("mod-toggle-{}-{}-{}", depth, idx, entry.key)))
                        .when(!entry_required, |d| {
                            d.cursor_pointer().on_click(move |_, _, cx| {
                                let path = path.clone();
                                let sid = server_id_owned.clone();
                                this_toggle.update(cx, |app, cx| {
                                    if app.config.graphics_mode == helios_core::config::GraphicsMode::Leve {
                                        return;
                                    }
                                    let new_val = app
                                        .config
                                        .get_mod_configuration(&sid)
                                        .and_then(|c| {
                                            let mut v = c.mods.clone();
                                            let mut cur: Option<&serde_json::Value> = None;
                                            for (i, p) in path.iter().enumerate() {
                                                if i == 0 {
                                                    cur = v.get(p);
                                                } else {
                                                    cur = cur
                                                        .and_then(|x| x.get("mods"))
                                                        .and_then(|m| m.get(p));
                                                }
                                            }
                                            match cur {
                                                Some(serde_json::Value::Bool(b)) => Some(*b),
                                                Some(serde_json::Value::Object(o)) => Some(
                                                    o.get("value").and_then(|x| x.as_bool()).unwrap_or(true),
                                                ),
                                                _ => None,
                                            }
                                        })
                                        .unwrap_or(!enabled);
                                    mods::set_mod_enabled_in_config(&mut app.config, &sid, &path, !new_val);
                                    app.save_config();
                                    app.refresh_mods_tab(cx);
                                    cx.notify();
                                });
                            })
                        })
                        .child(crate::theme::toggle_switch(enabled, entry_required)),
                );
            let block_inner = if depth == 0 {
                block.child(div().p(px(10.)).child(content_row))
            } else {
                block.child(div().py(px(10.)).pl(px(15.)).child(content_row))
            };
            out.push(block_inner.into_any_element());
        }
        out
    }

    fn render_tab_mods(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let server_bar = self.render_server_bar("servbar-mods", &this);
        let server_id = self.config.selected_server.clone().unwrap_or_default();
        let req = self.settings.mods.req.clone();
        let opt = self.settings.mods.opt.clone();
        let dropin = self.settings.mods.dropin.clone();
        let shaders = self.settings.mods.shaders.clone();
        let shader_selected = self.settings.mods.shader_selected.clone();
        let dropdown_open = self.settings.mods.shader_dropdown_open;

        let req_entries = self.render_mod_entries(&req, 0, true, &server_id, &this);

        let mut opt_list = div().flex().flex_col().w_full().bg(rgba(0x00000040)).rounded(px(3.)).text_size(px(12.));
        for (i, entry) in opt.iter().enumerate() {
            let this_toggle = this.clone();
            let sid = server_id.clone();
            let path = entry.path.clone();
            let enabled = entry.enabled;
            let group = format!("optmod-{}", i);
            let mut card = div()
                .id(SharedString::from(format!("optmod-{}", i)))
                .group(group.clone())
                .flex()
                .flex_col()
                .p(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .size(px(7.))
                                        .rounded(px(50.))
                                        .mr(px(15.))
                                        .bg(if enabled { c(0xa5c325) } else { c(0xc32625) }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_size(px(12.)).child(entry.name.clone()))
                                        .child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(c(0x9a9a9a))
                                                .child(format!("v{}", entry.version)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("opt-toggle-{}", i)))
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    let path = path.clone();
                                    let sid = sid.clone();
                                    let currently = enabled;
                                    this_toggle.update(cx, |app, cx| {
                                        if app.config.graphics_mode == helios_core::config::GraphicsMode::Leve {
                                            return;
                                        }
                                        mods::set_mod_enabled_in_config(&mut app.config, &sid, &path, !currently);
                                        app.save_config();
                                        app.refresh_mods_tab(cx);
                                        cx.notify();
                                    });
                                })
                                .child(crate::theme::toggle_switch(enabled, false)),
                        ),
                );
            if !entry.children.is_empty() {
                let children = self.render_mod_entries(&entry.children, 1, enabled, &server_id, &this);
                card = card.child(div().mt(px(10.)).flex().flex_col().children(children));
            }
            opt_list = opt_list.child(card);
        }

        let mut dropin_list = div().flex().flex_col().w_full().bg(rgba(0x00000040)).rounded(px(3.)).text_size(px(12.));
        for (i, dm) in dropin.iter().enumerate() {
            let this_toggle = this.clone();
            let this_remove = this.clone();
            let full = dm.full_name.clone();
            let full_remove = dm.full_name.clone();
            let enabled = !dm.disabled;
            dropin_list = dropin_list.child(
                div()
                    .id(SharedString::from(format!("dropin-{}", i)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .p(px(10.))
                    .when(enabled, |d| d.opacity(1.0))
                    .when(!enabled, |d| d.opacity(0.6))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .size(px(7.))
                                    .rounded(px(50.))
                                    .mr(px(15.))
                                    .bg(if enabled { c(0xa5c325) } else { c(0xc32625) }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(12.)).child(dm.name.clone()))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("dropin-remove-{}", i)))
                                            .text_size(px(10.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(0xc32625))
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .on_click(move |_, _, cx| {
                                                let full = full_remove.clone();
                                                this_remove.update(cx, |app, cx| {
                                                    let Some(server) = app.current_server() else { return };
                                                    let mods_dir = app
                                                        .config
                                                        .instance_directory()
                                                        .join(&server.raw.id)
                                                        .join("mods");
                                                    if !mods::delete_dropin_mod(&mods_dir, &full) {
                                                        let title = lang::js(
                                                            "settings.dropinMods.deleteFailedTitle",
                                                            &[("fullName", &full)],
                                                        );
                                                        let msg = lang::js("settings.dropinMods.deleteFailedMessage", &[]);
                                                        let ok = lang::js("settings.dropinMods.okButton", &[]);
                                                        app.show_alert(title, msg, ok, crate::app::OverlayCmd::Close, None);
                                                    }
                                                    app.refresh_mods_tab(cx);
                                                    cx.notify();
                                                });
                                            })
                                            .child(lang::js("settings.dropinMods.removeButton", &[])),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("dropin-toggle-{}", i)))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let full = full.clone();
                                this_toggle.update(cx, |app, cx| {
                                    let Some(server) = app.current_server() else { return };
                                    let mods_dir = app
                                        .config
                                        .instance_directory()
                                        .join(&server.raw.id)
                                        .join("mods");
                                    let _ = mods::toggle_dropin_mod(&mods_dir, &full, !enabled);
                                    app.refresh_mods_tab(cx);
                                    cx.notify();
                                });
                            })
                            .child(crate::theme::toggle_switch(enabled, false)),
                    ),
            );
        }

        let this_add_mods = this.clone();
        let this_add_shader = this.clone();
        let this_shader_select = this.clone();
        let selected_name = shaders
            .iter()
            .find(|s| s.full_name == shader_selected)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| shader_selected.clone());

        let mut shader_select = div()
            .id("shader-select")
            .relative()
            .flex_1()
            .child(
                div()
                    .id("shader-selected")
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_1()
                    .border_color(a(0x7e7e7e, 0.57))
                    .rounded(px(3.))
                    .bg(rgba(0x00000040))
                    .px(px(16.))
                    .py(px(6.))
                    .text_size(px(14.))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        this_shader_select.update(cx, |app, cx| {
                            app.settings.mods.shader_dropdown_open = !app.settings.mods.shader_dropdown_open;
                            cx.notify();
                        });
                    })
                    .child(selected_name)
                    .child(div().text_color(c(0x9a9a9a)).child("▾")),
            );
        if dropdown_open {
            let this = this.clone();
            let mut opts = div()
                .id("shader-options")
                .absolute()
                .top(px(32.))
                .left_0()
                .w_full()
                .bg(rgba(0x101010f0))
                .border_1()
                .border_color(a(0x7e7e7e, 0.57))
                .rounded(px(3.))
                .flex()
                .flex_col();
            for (i, pack) in shaders.iter().enumerate() {
                let this_opt = this.clone();
                let full = pack.full_name.clone();
                opts = opts.child(
                    div()
                        .id(SharedString::from(format!("shader-opt-{}", i)))
                        .px(px(16.))
                        .py(px(4.))
                        .text_size(px(12.))
                        .cursor_pointer()
                        .when(pack.full_name == shader_selected, |d| d.bg(rgba(0xffffff40)))
                        .hover(|s| s.bg(rgba(0xffffff40)))
                        .on_click(move |_, _, cx| {
                            let full = full.clone();
                            this_opt.update(cx, |app, cx| {
                                let Some(server) = app.current_server() else { return };
                                let inst_dir = app.config.instance_directory().join(&server.raw.id);
                                mods::set_enabled_shaderpack(&inst_dir, &full);
                                app.settings.mods.shader_selected = full.clone();
                                app.settings.mods.shader_dropdown_open = false;
                                cx.notify();
                            });
                        })
                        .child(pack.name.clone()),
                );
            }
            shader_select = shader_select.child(opts);
        }

        let this_add_mods_btn = this_add_mods.clone();
        let this_add_shader_btn = this_add_shader.clone();

        div()
            .flex()
            .flex_col()
            .w_full()
            .child(tab_header(
                &lang::ejs("settings.tabModsHeaderText", &[]),
                &lang::ejs("settings.tabModsHeaderDesc", &[]),
            ))
            .child(server_bar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .child(
                        div()
                            .pb(px(10.))
                            .mb(px(10.))
                            .border_b_1()
                            .border_color(wa(0.5))
                            .child(lang::ejs("settings.requiredMods", &[])),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .bg(rgba(0x00000040))
                            .rounded(px(3.))
                            .text_size(px(12.))
                            .children(req_entries),
                    )
                    .child(div().h(px(25.)))
                    .child(
                        div()
                            .pb(px(10.))
                            .mb(px(10.))
                            .border_b_1()
                            .border_color(wa(0.5))
                            .child(lang::ejs("settings.optionalMods", &[])),
                    )
                    .child(opt_list)
                    .child(div().h(px(25.)))
                    .child(
                        div()
                            .pb(px(10.))
                            .mb(px(10.))
                            .border_b_1()
                            .border_color(wa(0.5))
                            .child(lang::ejs("settings.dropinMods", &[])),
                    )
                    .child(
                        div()
                            .id("add-mods-btn")
                            .flex()
                            .items_center()
                            .h(px(50.))
                            .w_full()
                            .px(px(50.))
                            .mb(px(10.))
                            .bg(rgba(0x00000040))
                            .border_1()
                            .border_color(a(0x7e7e7e, 0.57))
                            .rounded(px(3.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0x36363640)))
                            .on_click(move |_, _, cx| {
                                this_add_mods_btn.update(cx, |app, cx| {
                                    let Some(server) = app.current_server() else { return };
                                    let mods_dir = app
                                        .config
                                        .instance_directory()
                                        .join(&server.raw.id)
                                        .join("mods");
                                    app.save_settings_values(cx);
                                    let title = lang::ejs("settings.addMods", &[]);
                                    crate::app::spawn_file_dialog(
                                        cx,
                                        title,
                                        crate::app::DialogMode::Files {
                                            filter_name: "Mods".into(),
                                            exts: vec!["jar".into(), "zip".into(), "litemod".into()],
                                            multiple: true,
                                        },
                                        move |app, files, cx| {
                                            if let Some(files) = files {
                                                mods::add_dropin_mods(&files, &mods_dir);
                                            }
                                            app.refresh_mods_tab(cx);
                                        },
                                    );
                                });
                            })
                            .child(lang::ejs("settings.addMods", &[]))
                            .child(
                                div()
                                    .ml(px(2.))
                                    .text_size(px(10.))
                                    .child(lang::ejs("settings.dropinRefreshNote", &[])),
                            ),
                    )
                    .child(dropin_list)
                    .child(div().h(px(25.)))
                    .child(
                        div()
                            .pb(px(10.))
                            .mb(px(10.))
                            .border_b_1()
                            .border_color(wa(0.5))
                            .child(lang::ejs("settings.shaderpacks", &[])),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(0xd3d3d3))
                            .my(px(10.))
                            .child(lang::ejs("settings.shaderpackDesc", &[])),
                    )
                    .child(
                        div()
                            .id("shader-row")
                            .flex()
                            .items_start()
                            .child(
                                div()
                                    .id("add-shader-btn")
                                    .px(px(11.))
                                    .py(px(6.))
                                    .mr(px(5.))
                                    .bg(rgba(0x00000040))
                                    .border_1()
                                    .border_color(a(0x7e7e7e, 0.57))
                                    .rounded(px(3.))
                                    .text_size(px(14.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0x36363640)))
                                    .on_click(move |_, _, cx| {
                                        this_add_shader_btn.update(cx, |app, cx| {
                                            let Some(server) = app.current_server() else { return };
                                            let inst_dir = app.config.instance_directory().join(&server.raw.id);
                                            let title = lang::ejs("settings.shaderpacks", &[]);
                                            crate::app::spawn_file_dialog(
                                                cx,
                                                title,
                                                crate::app::DialogMode::Files {
                                                    filter_name: "Shaderpacks".into(),
                                                    exts: vec!["zip".into()],
                                                    multiple: true,
                                                },
                                                move |app, files, cx| {
                                                    if let Some(files) = files {
                                                        mods::add_shaderpacks(&files, &inst_dir);
                                                    }
                                                    app.refresh_mods_tab(cx);
                                                },
                                            );
                                        });
                                    })
                                    .child("+"),
                            )
                            .child(shader_select),
                    ),
            )
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Java tab
    // -----------------------------------------------------------------

    fn render_slider(&self, is_max: bool, value: f64, min: f64, max: f64, this: &gpui::Entity<LauncherApp>) -> AnyElement {
        let pct = if max > min { ((value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
        let total = total_memory_gb();
        let bar_color = if value >= total / 2.0 {
            c(0xe86060)
        } else if value >= total / 4.0 {
            c(0xe8e18b)
        } else {
            c(0x8be88b)
        };
        let left = pct * SLIDER_W - 3.5;
        let this_down = this.clone();
        let this_move = this.clone();
        let this_up = this.clone();
        let this_up_out = this.clone();
        let id = if is_max { "ram-max" } else { "ram-min" };
        div()
            .id(id)
            .relative()
            .w(px(SLIDER_W as f32))
            .h(px(5.))
            .my(px(15.))
            .bg(c(0x808080))
            .rounded(px(3.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                let x = f32::from(ev.position.x);
                this_down.update(cx, |app, cx| {
                    app.settings.ram_drag = Some(crate::app::RamDrag {
                        is_max,
                        start_val: value,
                        start_x: x,
                    });
                    cx.notify();
                });
            })
            .on_mouse_move(move |ev, _, cx| {
                let x = f32::from(ev.position.x);
                this_move.update(cx, |app, cx| {
                    if let Some(drag) = app.settings.ram_drag {
                        if drag.is_max == is_max {
                            let delta = (x - drag.start_x) as f64 / SLIDER_W * (max - min);
                            let raw = drag.start_val + delta;
                            let snapped = (raw / 0.5).round() * 0.5;
                            app.apply_ram_value(is_max, snapped);
                            cx.notify();
                        }
                    }
                });
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                this_up.update(cx, |app, cx| {
                    app.settings.ram_drag = None;
                    cx.notify();
                });
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                this_up_out.update(cx, |app, cx| {
                    app.settings.ram_drag = None;
                    cx.notify();
                });
            })
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .h(px(5.))
                    .w(px((pct * SLIDER_W) as f32))
                    .rounded(px(3.))
                    .bg(bar_color),
            )
            .child(
                div()
                    .absolute()
                    .top(px(-7.5))
                    .left(px(left as f32))
                    .w(px(7.))
                    .h(px(20.))
                    .bg(gpui::white())
                    .rounded(px(3.))
                    .cursor_pointer(),
            )
            .into_any_element()
    }

    fn render_tab_java(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let server_bar = self.render_server_bar("servbar-java", &this);
        let Some(server) = self.current_server() else {
            return div().child(server_bar).into_any_element();
        };
        let sid = server.raw.id.clone();
        let ram_opt = server.raw.java_options.as_ref().and_then(|j| j.ram.as_ref());
        let min_bound = get_absolute_min_ram(ram_opt).min(0.5);
        let max_bound = get_absolute_max_ram(ram_opt);
        let jc = self.config.java_config(&sid).cloned().unwrap_or_default();
        let min_val = ram_to_gb(&jc.min_ram);
        let max_val = ram_to_gb(&jc.max_ram);
        let exec_path = jc.executable.clone().unwrap_or_else(|| "null".into());
        let details_text = self.settings.exec_details_text.clone();
        let total = format!("{:.1}G", (total_memory_gb() - 1.0).max(0.0));
        let avail = format!("{:.1}G", available_memory_gb());

        let max_slider = self.render_slider(true, max_val, min_bound, max_bound, &this);
        let min_slider = self.render_slider(false, min_val, min_bound, max_bound, &this);

        let this_choose = this.clone();
        let this_jvm_focus = this.clone();
        let jvm_major = server.effective_java.suggested_major;
        let jvm_link = if jvm_major >= 12 {
            format!("https://docs.oracle.com/en/java/javase/{}/docs/specs/man/java.html#extra-options-for-java", jvm_major)
        } else if jvm_major >= 11 {
            "https://docs.oracle.com/en/java/javase/11/tools/java.html#GUID-3B1CE181-CD30-4178-9602-230B800D4FAE".to_string()
        } else if jvm_major >= 9 {
            format!("https://docs.oracle.com/javase/{}/tools/java.htm", jvm_major)
        } else {
            format!("https://docs.oracle.com/javase/{}/docs/technotes/tools/windows/java.html", jvm_major)
        };
        let path_suffix = "bin\\javaw.exe";
        let java_req_desc = lang::js("settings.java.requiresJava", &[("major", &jvm_major.to_string())]);
        let path_desc = lang::ejs("settings.javaPathDesc", &[("pathSuffix", path_suffix)]);
        let jvm_link_label = lang::js("settings.java.availableOptions", &[("major", &jvm_major.to_string())]);

        div()
            .flex()
            .flex_col()
            .w_full()
            .child(tab_header(
                &lang::ejs("settings.tabJavaHeaderText", &[]),
                &lang::ejs("settings.tabJavaHeaderDesc", &[]),
            ))
            .child(server_bar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .mb(px(20.))
                    .border_b_1()
                    .border_color(wa(0.5))
                    .child(
                        div()
                            .mb(px(10.))
                            .pb(px(5.))
                            .border_b_1()
                            .border_color(wa(0.5))
                            .text_size(px(13.))
                            .child(lang::ejs("settings.memoryTitle", &[])),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .w_full()
                            .child(
                                div()
                                    .w(relative(0.69))
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .child(lang::ejs("settings.maxRAM", &[])),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(max_slider)
                                            .child(
                                                div()
                                                    .text_size(px(14.))
                                                    .mr(px(4.))
                                                    .child(format!("{:.1}G", max_val)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .child(lang::ejs("settings.minRAM", &[])),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(min_slider)
                                            .child(
                                                div()
                                                    .text_size(px(14.))
                                                    .mr(px(4.))
                                                    .child(format!("{:.1}G", min_val)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .my(px(20.))
                                            .text_size(px(10.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(0xd3d3d3))
                                            .child(lang::ejs("settings.memoryDesc", &[])),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .mr(px(30.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(0x9a9a9a))
                                                    .child(lang::ejs("settings.memoryTotalTitle", &[])),
                                            )
                                            .child(div().text_size(px(16.)).text_color(c(0xd3d3d3)).child(total)),
                                    )
                                    .child(div().h(px(30.)))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(0x9a9a9a))
                                                    .child(lang::ejs("settings.memoryAvailableTitle", &[])),
                                            )
                                            .child(div().text_size(px(16.)).text_color(c(0xd3d3d3)).child(avail)),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .mb(px(20.))
                    .mt(px(20.))
                    .border_b_1()
                    .border_color(wa(0.5))
                    .child(
                        div()
                            .mb(px(10.))
                            .text_size(px(13.))
                            .child(lang::ejs("settings.javaExecutableTitle", &[])),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(0x9a9a9a))
                            .when(self.settings.exec_details_ok == Some(true), |d| d.text_color(c(0xa5c325)))
                            .when(self.settings.exec_details_ok == Some(false), |d| d.text_color(c(0xc32625)))
                            .child(details_text),
                    )
                    .child(
                        div()
                            .flex()
                            .w(relative(0.9))
                            .mt(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .px(px(5.))
                                    .bg(a(0x7e7e7e, 0.57))
                                    .rounded_l(px(3.))
                                    .child(img("assets/images/icons/png/java.png").size(px(20.))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(32.))
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .bg(rgba(0x00000040))
                                    .border_1()
                                    .border_color(a(0x7e7e7e, 0.57))
                                    .text_size(px(12.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(exec_path.clone()),
                            )
                            .child(
                                div()
                                    .id("java-choose")
                                    .flex()
                                    .items_center()
                                    .px(px(7.))
                                    .h(px(32.))
                                    .bg(a(0x7e7e7e, 0.57))
                                    .rounded_r(px(3.))
                                    .text_size(px(12.))
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.85))
                                    .on_click(move |_, _, cx| {
                                        this_choose.update(cx, |app, cx| {
                                            app.save_settings_values(cx);
                                            let title = lang::ejs("settings.javaExecSelDialogTitle", &[]);
                                            crate::app::spawn_file_dialog(
                                                cx,
                                                title,
                                                crate::app::DialogMode::Files {
                                                    filter_name: lang::js("settings.fileSelectors.executables", &[]),
                                                    exts: vec!["exe".into()],
                                                    multiple: false,
                                                },
                                                |app, files, cx| {
                                                    if let Some(path) = files.and_then(|f| f.into_iter().next()) {
                                                        if let Some(sid) = app.config.selected_server.clone() {
                                                            if let Some(jc) = app.config.java_config_mut(&sid) {
                                                                jc.executable = Some(path.to_string_lossy().into_owned());
                                                            }
                                                        }
                                                        app.save_config();
                                                        app.populate_java_details(cx);
                                                    }
                                                },
                                            );
                                        });
                                    })
                                    .child(lang::ejs("settings.javaExecSelButtonText", &[])),
                            ),
                    )
                    .child(
                        div()
                            .my(px(20.))
                            .text_size(px(10.))
                            .text_color(c(0xd3d3d3))
                            .child(lang::ejs("settings.javaExecDesc", &[]))
                            .child(div().font_family(FONT_MEDIUM).child(java_req_desc))
                            .child(div().child(path_desc)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .child(
                        div()
                            .mb(px(10.))
                            .text_size(px(13.))
                            .child(lang::ejs("settings.jvmOptsTitle", &[])),
                    )
                    .child(
                        div()
                            .flex()
                            .w(relative(0.9))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .px(px(5.))
                                    .bg(a(0x7e7e7e, 0.57))
                                    .rounded_l(px(3.))
                                    .child(img("assets/images/icons/png/java.png").size(px(20.))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(32.))
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .bg(rgba(0x00000040))
                                    .border_1()
                                    .border_color(a(0x7e7e7e, 0.57))
                                    .rounded_r(px(3.))
                                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                        this_jvm_focus.update(cx, |app, inner| {
                                            app.jvm_input.update(inner, |inp, icx| inp.focus(window, icx));
                                            inner.notify();
                                        });
                                    })
                                    .child(self.jvm_input.clone()),
                            ),
                    )
                    .child(
                        div()
                            .my(px(20.))
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(0xd3d3d3))
                            .child(lang::ejs("settings.jvmOptsDesc", &[]))
                            .child(
                                div()
                                    .id("jvm-link")
                                    .mt(px(2.))
                                    .text_color(c(0xcacacabf))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(c(0xffffffbf)))
                                    .on_click(move |_, _, _| crate::app::open_url(&jvm_link))
                                    .child(jvm_link_label),
                            ),
                    ),
            )
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Launcher tab
    // -----------------------------------------------------------------

    fn render_tab_launcher(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let allow_pre = self.config.settings.launcher.allow_prerelease;
        let data_dir = self.config.settings.launcher.data_directory.clone();
        let pre_desc: Vec<String> = html_lines(&lang::ejs("settings.allowPrereleaseDesc", &[]));
        let data_desc: Vec<String> = html_lines(&lang::ejs("settings.dataDirectoryDesc", &[]));

        let this_pre = this.clone();
        let this_dir = this.clone();

        div()
            .flex()
            .flex_col()
            .w_full()
            .child(tab_header(
                &lang::ejs("settings.launcherTabHeaderText", &[]),
                &lang::ejs("settings.launcherTabHeaderDesc", &[]),
            ))
            .child(
                div()
                    .id("toggle-prerelease")
                    .flex()
                    .items_center()
                    .justify_between()
                    .w(relative(0.75))
                    .py(px(20.))
                    .border_b_1()
                    .border_color(wa(0.5))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        this_pre.update(cx, |app, cx| {
                            app.config.settings.launcher.allow_prerelease = !app.config.settings.launcher.allow_prerelease;
                            app.save_config();
                            app.settings.update = UpdateStatus::Idle;
                            app.check_for_updates(true, cx);
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(
                                div()
                                    .font_family(FONT_MEDIUM)
                                    .text_size(px(14.))
                                    .child(lang::ejs("settings.allowPrereleaseTitle", &[])),
                            )
                            .children(
                                pre_desc
                                    .iter()
                                    .map(|l| div().mt(px(4.)).text_size(px(12.)).child(l.clone())),
                            ),
                    )
                    .child(crate::theme::toggle_switch(allow_pre, false)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .mb(px(20.))
                    .mt(px(20.))
                    .border_b_1()
                    .border_color(wa(0.5))
                    .child(
                        div()
                            .mb(px(10.))
                            .font_family(FONT_MEDIUM)
                            .text_size(px(14.))
                            .child(lang::ejs("settings.dataDirectoryTitle", &[])),
                    )
                    .child(
                        div()
                            .flex()
                            .w(relative(0.9))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .px(px(5.))
                                    .bg(a(0x7e7e7e, 0.57))
                                    .rounded_l(px(3.))
                                    .child(img("assets/images/icons/png/folder.png").size(px(20.))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(32.))
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .bg(rgba(0x00000040))
                                    .border_1()
                                    .border_color(a(0x7e7e7e, 0.57))
                                    .text_size(px(12.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(data_dir.clone()),
                            )
                            .child(
                                div()
                                    .id("data-dir-choose")
                                    .flex()
                                    .items_center()
                                    .px(px(7.))
                                    .h(px(32.))
                                    .bg(a(0x7e7e7e, 0.57))
                                    .rounded_r(px(3.))
                                    .text_size(px(12.))
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.85))
                                    .on_click(move |_, _, cx| {
                                        this_dir.update(cx, |app, cx| {
                                            app.save_settings_values(cx);
                                            let title = lang::ejs("settings.selectDataDirectory", &[]);
                                            crate::app::spawn_file_dialog(
                                                cx,
                                                title,
                                                crate::app::DialogMode::Folder,
                                                |app, picked, cx| {
                                                    if let Some(folder) = picked.and_then(|f| f.into_iter().next()) {
                                                        app.config.set_data_directory(folder.to_string_lossy().into_owned());
                                                        let data = app.config.data_directory();
                                                        app.distro_api.set_dirs(
                                                            &helios_core::paths::common_dir(&data),
                                                            &helios_core::paths::instance_dir(&data),
                                                        );
                                                        if let Some(distro) = app.distro.clone() {
                                                            for serv in &distro.servers {
                                                                app.config.ensure_java_config(
                                                                    &serv.raw.id,
                                                                    &serv.effective_java.as_props(),
                                                                    serv.raw.java_options.as_ref().and_then(|j| j.ram.as_ref()),
                                                                );
                                                            }
                                                        }
                                                        app.save_config();
                                                        app.refresh_mods_tab(cx);
                                                        app.populate_java_details(cx);
                                                    }
                                                },
                                            );
                                        });
                                    })
                                    .child(lang::ejs("settings.chooseFolder", &[])),
                            ),
                    )
                    .child(
                        div()
                            .my(px(20.))
                            .w(relative(0.89))
                            .text_size(px(10.))
                            .text_color(c(0xd3d3d3))
                            .children(
                                data_desc
                                    .iter()
                                    .map(|l| div().child(l.clone())),
                            ),
                    ),
            )
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Instances tab
    // -----------------------------------------------------------------

    pub fn refresh_instances(&mut self, cx: &mut Context<Self>) {
        let Some(distro) = self.distro.clone() else {
            self.settings.instances.clear();
            self.settings.instances_loading = false;
            self.settings.instances_loaded = true;
            cx.notify();
            return;
        };
        self.settings.instances_loading = true;
        cx.notify();
        let instance_dir = self.config.instance_directory();
        let servers: Vec<(String, String)> = distro
            .servers
            .iter()
            .map(|s| (s.raw.id.clone(), s.raw.name.clone()))
            .collect();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let list = cx
                .background_executor()
                .spawn(async move {
                    servers
                        .iter()
                        .map(|(id, name)| {
                            helios_core::instances::inspect_instance(&instance_dir, id, name)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.settings.instances = list;
                app.settings.instances_loading = false;
                app.settings.instances_loaded = true;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn delete_instance(&mut self, server_id: String, cx: &mut Context<Self>) {
        self.overlay = None;
        let instance_dir = self.config.instance_directory();
        let sid = server_id.clone();
        let this = cx.entity();
        cx.spawn(async move |_weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    helios_core::instances::delete_instance(&instance_dir, &sid)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(_) => log::info!("Deleted instance data for {}", server_id),
                    Err(e) => {
                        log::error!("Failed to delete instance data for {}: {}", server_id, e);
                        let title = lang::ejs("settings.instancesDeleteTitle", &[]);
                        let desc = lang::ejs("settings.instancesDeleteError", &[("error", &e.to_string())]);
                        let ok = lang::ejs("settings.instancesOk", &[]);
                        app.show_alert(title, desc, ok, OverlayCmd::Close, None);
                    }
                }
                app.refresh_instances(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn fmt_bytes(bytes: u64) -> String {
        const KB: f64 = 1024.0;
        let b = bytes as f64;
        if b >= KB * KB * KB {
            format!("{:.2} GB", b / (KB * KB * KB))
        } else if b >= KB * KB {
            format!("{:.1} MB", b / (KB * KB))
        } else if b >= KB {
            format!("{:.0} KB", b / KB)
        } else {
            format!("{} B", bytes)
        }
    }

    fn render_tab_instances(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let this_refresh = this.clone();
        let loading = self.settings.instances_loading;
        let selected_id = self.config.selected_server.clone().unwrap_or_default();
        let items = self.settings.instances.clone();

        let header = div()
            .flex()
            .items_start()
            .justify_between()
            .w_full()
            .mb(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .font_family(FONT_MEDIUM)
                            .text_size(px(20.))
                            .child(lang::ejs("settings.instancesTabHeaderText", &[])),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .child(lang::ejs("settings.instancesTabHeaderDesc", &[])),
                    ),
            )
            .child(
                div()
                    .id("instances-refresh")
                    .px(px(12.))
                    .h(px(28.))
                    .mt(px(2.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(a(0x7e7e7e, 0.57))
                    .rounded(px(3.))
                    .text_size(px(12.))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .on_click(move |_, _, cx| {
                        this_refresh.update(cx, |app, cx| app.refresh_instances(cx));
                    })
                    .child(lang::ejs("settings.instancesRefresh", &[])),
            );

        let mut col = div()
            .flex()
            .flex_col()
            .w(relative(0.75))
            .child(header);

        if items.is_empty() {
            let msg = if loading {
                lang::ejs("settings.instancesLoading", &[])
            } else {
                lang::ejs("settings.instancesEmpty", &[])
            };
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(c(0x9a9a9a))
                    .child(msg),
            );
        }

        for info in items {
            let is_selected = info.server_id == selected_id && info.exists;
            let this_del = this.clone();
            let sid = info.server_id.clone();
            let sname = info.server_name.clone();
            let path = info.path.clone();
            let exists = info.exists;
            let stats = lang::ejs(
                "settings.instancesStats",
                &[
                    ("size", &Self::fmt_bytes(info.size_bytes)),
                    ("worlds", &info.worlds.to_string()),
                    ("mods", &info.mods.to_string()),
                    ("screenshots", &info.screenshots.to_string()),
                ],
            );

            let card = div()
                .id(SharedString::from(format!("inst-{}", info.server_id)))
                .flex()
                .flex_col()
                .w_full()
                .mb(px(10.))
                .p(px(14.))
                .bg(rgba(0x00000040))
                .border_1()
                .border_color(if is_selected { a(0xffffff, 0.55) } else { a(0x7e7e7e, 0.57) })
                .rounded(px(3.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .font_family(FONT_MEDIUM)
                                        .text_size(px(14.))
                                        .child(info.server_name.clone()),
                                )
                                .when(is_selected, |d| {
                                    d.child(
                                        div()
                                            .ml(px(8.))
                                            .px(px(6.))
                                            .py(px(1.))
                                            .rounded(px(2.))
                                            .bg(a(0x7e7e7e, 0.45))
                                            .text_size(px(9.))
                                            .text_color(c(0xd3d3d3))
                                            .child(lang::ejs("settings.instancesSelected", &[])),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(c(0x9a9a9a))
                                .child(info.server_id.clone()),
                        ),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .text_size(px(11.))
                        .text_color(c(0xc1c1c1))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(info.path.clone()),
                )
                .child(
                    div()
                        .mt(px(6.))
                        .text_size(px(11.))
                        .text_color(if exists { c(0xd3d3d3) } else { c(0x9a9a9a) })
                        .child(if exists {
                            stats
                        } else {
                            lang::ejs("settings.instancesNotInstalled", &[])
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .mt(px(10.))
                        .child(
                            div()
                                .id(SharedString::from(format!("inst-open-{}", info.server_id)))
                                .h(px(26.))
                                .px(px(12.))
                                .mr(px(8.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .border_1()
                                .border_color(a(0x7e7e7e, 0.57))
                                .rounded(px(3.))
                                .text_size(px(11.))
                                .when(exists, |d| {
                                    d.cursor_pointer()
                                        .hover(|s| s.opacity(0.8))
                                        .on_click(move |_, _, _| {
                                            let _ = opener::open(&path);
                                        })
                                })
                                .when(!exists, |d| d.text_color(wa(0.5)))
                                .child(lang::ejs("settings.instancesOpenFolder", &[])),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("inst-del-{}", info.server_id)))
                                .h(px(26.))
                                .px(px(12.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .border_1()
                                .border_color(a(0x7e7e7e, 0.57))
                                .rounded(px(3.))
                                .text_size(px(11.))
                                .when(exists, |d| {
                                    d.cursor_pointer()
                                        .hover(|s| s.opacity(0.8))
                                        .on_click(move |_, _, cx| {
                                            let sid = sid.clone();
                                            let sname = sname.clone();
                                            this_del.update(cx, |app, cx| {
                                                let title = lang::ejs("settings.instancesDeleteTitle", &[]);
                                                let desc = lang::ejs(
                                                    "settings.instancesDeleteConfirm",
                                                    &[("server", &sname)],
                                                );
                                                let ack = lang::ejs("settings.instancesDeleteAck", &[]);
                                                let cancel = lang::ejs("settings.instancesDeleteCancel", &[]);
                                                app.show_alert(
                                                    title,
                                                    desc,
                                                    ack,
                                                    OverlayCmd::DeleteInstance { server_id: sid },
                                                    Some((cancel, OverlayCmd::Close)),
                                                );
                                                cx.notify();
                                            });
                                        })
                                })
                                .when(!exists, |d| d.text_color(wa(0.5)))
                                .child(lang::ejs("settings.instancesDelete", &[])),
                        ),
                );
            col = col.child(card);
        }
        col.into_any_element()
    }
    // -----------------------------------------------------------------
    // About tab
    // -----------------------------------------------------------------

    fn release_for_about(&self) -> Option<&crate::app::GithubRelease> {
        match &self.settings.update {
            UpdateStatus::Available { release, .. } => Some(release),
            UpdateStatus::UpToDate { release, .. } => release.as_ref(),
            _ => self.settings.releases.first(),
        }
    }

    fn render_changelog(&self, release: Option<&crate::app::GithubRelease>, label: &str, title: &str, link: Option<(&str, &str)>) -> AnyElement {
        let body_items: Vec<crate::rich::RichItem> = match release {
            Some(r) if !r.body.trim().is_empty() => rich::parse_markdown(&r.body),
            _ => vec![crate::rich::RichItem::Text {
                text: lang::ejs("settings.noReleaseNotes", &[]),
                bold: false,
                italic: false,
                code: false,
                link: None,
                heading: 0,
            }],
        };
        let on_link: std::rc::Rc<dyn Fn(&str, &mut Window, &mut App)> = std::rc::Rc::new(|href, _w, _cx| {
            crate::app::open_url(href);
        });
        let body = rich::render_rich(&body_items, 12.0, gpui::white(), None, on_link);
        let mut container = div()
            .flex()
            .flex_col()
            .w(relative(0.75))
            .bg(rgba(0x00000040))
            .border_1()
            .border_color(a(0x7e7e7e, 0.57))
            .rounded(px(3.))
            .mb(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(15.))
                    .child(
                        div()
                            .pb(px(10.))
                            .mb(px(10.))
                            .border_b_1()
                            .border_color(a(0x7e7e7e, 0.57))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(0x9a9a9a))
                                    .child(label.to_string()),
                            )
                            .child(div().text_size(px(13.)).child(title.to_string())),
                    )
                    .child(div().max_h(px(190.)).overflow_hidden().child(body)),
            );
        if let Some((link_label, url)) = link {
            let url = url.to_string();
            container = container.child(
                div().px(px(15.)).pb(px(6.)).child(
                    div()
                        .id("changelog-link")
                        .text_size(px(10.))
                        .text_color(c(0x9a9a9a))
                        .cursor_pointer()
                        .hover(|s| s.text_color(c(0xa5a5a5)))
                        .on_click(move |_, _, _| {
                            if url.starts_with("http") {
                                crate::app::open_url(&url);
                            }
                        })
                        .child(link_label.to_string()),
                ),
            );
        }
        container.into_any_element()
    }

    fn render_tab_about(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let app_name = lang::ejs("app.title", &[]);
        let version = LAUNCHER_VERSION.to_string();
        let source_url = lang::ejs("settings.sourceGithubLink", &[]);
        let support_url = lang::ejs("settings.supportLink", &[]);
        let release = self.release_for_about().cloned();
        let notes_url = release
            .as_ref()
            .map(|r| r.html_url.clone())
            .unwrap_or_else(|| "https://github.com/dscalzi/HeliosLauncher/releases".to_string());
        let source_url2 = source_url.clone();
        let support_url2 = support_url.clone();
        let this_logs = this.clone();

        let mut col = div()
            .flex()
            .flex_col()
            .w_full()
            .child(tab_header(
                &lang::ejs("settings.aboutTabHeaderText", &[]),
                &lang::ejs("settings.aboutTabHeaderDesc", &[]),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .mb(px(20.))
                    .bg(rgba(0x00000040))
                    .border_1()
                    .border_color(a(0x7e7e7e, 0.57))
                    .rounded(px(3.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .p(px(15.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .pb(px(5.))
                                    .border_b_1()
                                    .border_color(a(0x7e7e7e, 0.57))
                                    .child(img("assets/images/ArkamonLogo.png").size(px(44.)).p(px(3.)))
                                    .child(div().pl(px(10.)).text_size(px(23.)).child(app_name.clone())),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .pt(px(10.))
                                    .child(
                                        div()
                                            .size(px(15.))
                                            .rounded(px(50.))
                                            .bg(c(0x23aa23))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.))
                                            .font_weight(FontWeight::BOLD)
                                            .mx(px(12.))
                                            .my(px(8.))
                                            .child("✓"),
                                    )
                                    .child(
                                        div()
                                            .ml(px(10.))
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .font_family(FONT_MEDIUM)
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_size(px(12.))
                                                    .text_color(c(0x23aa23))
                                                    .child(lang::ejs("settings.stableRelease", &[])),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(0x9a9a9a))
                                                    .child(format!("{}{}", lang::ejs("settings.versionText", &[]), version)),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .px(px(15.))
                            .mb(px(6.))
                            .child(
                                div()
                                    .id("about-source")
                                    .px(px(5.))
                                    .text_size(px(10.))
                                    .text_color(c(0x9a9a9a))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(c(0xa5a5a5)))
                                    .on_click(move |_, _, _| crate::app::open_url(&source_url2))
                                    .child(lang::ejs("settings.sourceGithub", &[])),
                            )
                            .child(
                                div()
                                    .id("about-support")
                                    .px(px(5.))
                                    .text_size(px(10.))
                                    .text_color(c(0x9a9a9a))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(c(0xa5a5a5)))
                                    .on_click(move |_, _, _| crate::app::open_url(&support_url2))
                                    .child(lang::ejs("settings.support", &[])),
                            )
                            .child(
                                div()
                                    .id("about-console")
                                    .px(px(5.))
                                    .text_size(px(10.))
                                    .text_color(c(0x9a9a9a))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(c(0xa5a5a5)))
                                    .on_click(move |_, _, cx| {
                                        this_logs.update(cx, |app, cx| {
                                            app.settings.logs_open = !app.settings.logs_open;
                                            if app.settings.logs_open {
                                                let logs = app.log_buf.lock().map(|b| b.join("\n")).unwrap_or_default();
                                                app.settings.logs_text = logs;
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .child(lang::ejs("settings.devToolsConsole", &[])),
                            ),
                    ),
            );
        col = col.child(self.render_changelog(
            release.as_ref(),
            &lang::ejs("settings.releaseNotes", &[]),
            &lang::ejs("settings.changelog", &[]),
            Some((&lang::ejs("settings.viewReleaseNotes", &[]), &notes_url)),
        ));
        if self.settings.logs_open {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .mb(px(20.))
                    .bg(rgba(0x00000080))
                    .border_1()
                    .border_color(a(0x7e7e7e, 0.57))
                    .rounded(px(3.))
                    .p(px(10.))
                    .max_h(px(200.))
                    .overflow_hidden()
                    .text_size(px(10.))
                    .font_family("Consolas")
                    .child(self.settings.logs_text.clone()),
            );
        }
        col.into_any_element()
    }

    // -----------------------------------------------------------------
    // Updates tab
    // -----------------------------------------------------------------

    fn render_tab_updates(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let (headline, action_label, action_cmd): (String, String, Option<OverlayCmd>) = match &self.settings.update {
            UpdateStatus::Checking => (
                lang::js("settings.updates.checkingForUpdatesButton", &[]),
                lang::js("settings.updates.checkingForUpdatesButton", &[]),
                None,
            ),
            UpdateStatus::Updating { .. } => (
                lang::js("settings.updates.downloadingButton", &[]),
                lang::js("settings.updates.downloadingButton", &[]),
                None,
            ),
            UpdateStatus::Available { release, prerelease } => (
                if *prerelease {
                    lang::js("settings.updates.newPreReleaseTitle", &[])
                } else {
                    lang::js("settings.updates.newReleaseTitle", &[])
                },
                lang::js("settings.updates.downloadButton", &[]),
                None,
            ),
            UpdateStatus::UpToDate { .. } => (
                lang::js("settings.updates.latestVersionTitle", &[]),
                lang::js("settings.updates.checkForUpdatesButton", &[]),
                None,
            ),
            UpdateStatus::Idle => (
                lang::js("settings.updates.latestVersionTitle", &[]),
                lang::js("settings.updates.checkForUpdatesButton", &[]),
                None,
            ),
            UpdateStatus::Error(e) => (
                format!("{} ({})", lang::js("settings.updates.latestVersionTitle", &[]), e),
                lang::js("settings.updates.checkForUpdatesButton", &[]),
                None,
            ),
        };
        let release = self.release_for_about().cloned();
        let available = matches!(self.settings.update, UpdateStatus::Available { .. });
        let updating = matches!(self.settings.update, UpdateStatus::Updating { .. });
        // When an update is available show the new version (not the running one).
        let version = match &self.settings.update {
            UpdateStatus::Available { release, .. } => {
                release.tag.trim().trim_start_matches('v').to_string()
            }
            UpdateStatus::Updating { version } => version.clone(),
            _ => LAUNCHER_VERSION.to_string(),
        };
        let this_btn = this.clone();
        let mut action = div().pt(px(10.)).text_size(px(14.)).font_weight(FontWeight::BOLD);
        {
            let clickable = available || (!updating && action_cmd.is_none());
            let this_c = this_btn.clone();
            let mut btn = div()
                .id("update-action")
                .pl(px(10.))
                .flex()
                .flex_col()
                .child(action_label.clone());
            if clickable {
                btn = btn.cursor_pointer().hover(|s| s.opacity(0.8)).on_click(move |_, _, cx| {
                    if available {
                        // Download + swap + restart automatically (no GitHub visit).
                        this_c.update(cx, |app, cx| app.apply_update_now(cx));
                    } else {
                        this_c.update(cx, |app, cx| app.check_for_updates(true, cx));
                    }
                });
            }
            action = action.child(btn);
        }

        let mut col = div()
            .flex()
            .flex_col()
            .w_full()
            .child(tab_header(
                &lang::ejs("settings.launcherUpdatesHeaderText", &[]),
                &lang::ejs("settings.launcherUpdatesHeaderDesc", &[]),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(relative(0.75))
                    .mb(px(20.))
                    .bg(rgba(0x00000040))
                    .border_1()
                    .border_color(a(0x7e7e7e, 0.57))
                    .rounded(px(3.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .p(px(15.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .pb(px(5.))
                                    .border_b_1()
                                    .border_color(a(0x7e7e7e, 0.57))
                                    .child(
                                        div()
                                            .pl(px(10.))
                                            .text_size(px(16.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(headline),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .py(px(10.))
                                    .border_b_1()
                                    .border_color(a(0x7e7e7e, 0.57))
                                    .child(
                                        div()
                                            .size(px(15.))
                                            .rounded(px(50.))
                                            .bg(c(0x23aa23))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.))
                                            .font_weight(FontWeight::BOLD)
                                            .mx(px(12.))
                                            .my(px(8.))
                                            .child("✓"),
                                    )
                                    .child(
                                        div()
                                            .ml(px(10.))
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .font_family(FONT_MEDIUM)
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_size(px(12.))
                                                    .text_color(c(0x23aa23))
                                                    .child(lang::ejs("settings.stableRelease", &[])),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(0x9a9a9a))
                                                    .child(format!("{}{}", lang::ejs("settings.versionText", &[]), version)),
                                            ),
                                    ),
                            )
                            .child(action),
                    ),
            );
        let whats_new_title = release
            .as_ref()
            .map(|r| {
                if !r.name.trim().is_empty() {
                    r.name.clone()
                } else {
                    format!("Release {}", r.tag)
                }
            })
            .unwrap_or_else(|| lang::ejs("settings.updateReleaseNotes", &[]));
        col = col.child(self.render_changelog(
            release.as_ref(),
            &lang::ejs("settings.whatsNew", &[]),
            &whats_new_title,
            None,
        ));
        col.into_any_element()
    }
}
