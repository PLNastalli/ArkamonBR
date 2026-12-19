use std::rc::Rc;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, IntoElement, MouseButton, ObjectFit,
    SharedString, Transformation, Window, div, img, percentage, prelude::*, px, relative, rgba, svg,
};
use helios_core::lang;

use crate::app::{AccountAfterSelect, LauncherApp, Overlay, OverlayCmd, SettingsTab, View};
use crate::rich;
use crate::theme::{a, c, wa};

impl LauncherApp {
    pub fn handle_overlay_cmd(&mut self, cmd: OverlayCmd, _window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            OverlayCmd::None => {}
            OverlayCmd::Close => {
                self.overlay = None;
            }
            OverlayCmd::Quit => {
                cx.quit();
            }
            OverlayCmd::LaunchFailureOk => {
                self.overlay = None;
                self.launch_idle();
            }
            OverlayCmd::InstallJava { major, distribution, supported, launch_after } => {
                self.install_java(major, distribution, launch_after, cx);
            }
            OverlayCmd::JavaUnderstood => {
                self.overlay = None;
                self.launch_idle();
            }
            OverlayCmd::JavaGoBack { major, supported, launch_after } => {
                let title = lang::js("landing.systemScan.javaRequired", &[]);
                let major_s = major.to_string();
                let desc = lang::js("landing.systemScan.javaRequiredMessage", &[("major", &major_s)]);
                let ack = lang::js("landing.systemScan.javaRequiredDismiss", &[]);
                let dismiss = lang::js("landing.systemScan.javaRequiredCancel", &[]);
                let _ = supported;
                self.show_alert(
                    title,
                    desc,
                    ack,
                    OverlayCmd::JavaUnderstood,
                    Some((dismiss, OverlayCmd::JavaRescan { launch_after })),
                );
            }
            OverlayCmd::JavaRescan { launch_after } => {
                self.overlay = None;
                if let Some(server) = self.current_server() {
                    self.system_scan(server, launch_after, cx);
                } else {
                    self.launch_idle();
                }
            }
            OverlayCmd::OpenLoginOptions => {
                self.open_login_options_from_overlay(cx);
            }
            OverlayCmd::SelectAnotherAccount => {
                self.select_first_remaining_account(cx);
            }
            OverlayCmd::ConfirmLogout { uuid, is_last } => {
                self.process_logout(uuid, is_last, cx);
            }
            OverlayCmd::OpenUrl(url) => {
                crate::app::open_url(&url);
                self.overlay = None;
            }
            OverlayCmd::MsCancel => {
                self.cancel_ms_login(cx);
            }
            OverlayCmd::DeleteInstance { server_id } => {
                self.delete_instance(server_id, cx);
            }
        }
        cx.notify();
    }

    pub fn confirm_server_selection(&mut self, server_id: String, cx: &mut Context<Self>) {
        if self.view == View::Settings {
            self.save_settings_values(cx);
        }
        self.config.selected_server = Some(server_id.clone());
        self.save_config();
        self.overlay = None;
        self.refresh_server_status(cx);
        self.refresh_mods_tab(cx);
        self.populate_java_details(cx);
        self.load_settings_inputs(cx);
        cx.notify();
    }

    pub fn confirm_account_selection(&mut self, uuid: String, after: AccountAfterSelect, cx: &mut Context<Self>) {
        let acc = self.config.set_selected_account(&uuid);
        self.save_config();
        self.overlay = None;
        if acc.is_some() {
            match after {
                AccountAfterSelect::Validate => {
                    self.validate_selected_account(cx);
                }
                AccountAfterSelect::GoLanding => {
                    self.enter_landing(cx);
                }
            }
        }
        cx.notify();
    }

    pub fn render_overlay(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let overlay = self.overlay.clone()?;
        let this = cx.entity();
        let on_link: Rc<dyn Fn(&str, &mut Window, &mut App)> = Rc::new(|href, _w, _cx| {
            crate::app::open_url(href);
        });

        let content: AnyElement = match overlay {
            Overlay::Alert { title, desc, ack_label, dismiss_label, ack, dismiss } => {
                let items = rich::parse_html(&desc);
                let desc_el = rich::render_rich(&items, 12.0, gpui::white(), Some(px(300.)), on_link.clone());
                let this_ack = this.clone();
                let ack_cmd = ack.clone();
                let this_dismiss = this.clone();
                let dismiss_cmd = dismiss.clone();
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .w(px(300.))
                    .py(px(15.))
                    .text_center()
                    .child(
                        div()
                            .font_family(crate::theme::FONT_MEDIUM)
                            .text_size(px(20.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_center()
                            .mt(px(8.))
                            .child(title),
                    )
                    .child(
                        div()
                            .mt(px(8.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .flex()
                            .justify_center()
                            .child(desc_el),
                    )
                    .child(
                        div()
                            .id("ov-ack")
                            .mt(px(8.))
                            .px(px(8.))
                            .h(px(21.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .border_1()
                            .border_color(gpui::white())
                            .rounded(px(2.))
                            .font_family(crate::theme::FONT_MEDIUM)
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_size(px(12.))
                            .cursor_pointer()
                            .hover(|s| s.shadow_lg().border_color(gpui::white()))
                            .active(|s| s.opacity(0.75))
                            .on_click(move |_, window, cx| {
                                this_ack.update(cx, |app, cx| {
                                    app.handle_overlay_cmd(ack_cmd.clone(), window, cx);
                                });
                            })
                            .child(ack_label),
                    )
                    .when_some(dismiss_label, |el, label| {
                        el.child(
                            div()
                                .id("ov-dismiss")
                                .mt(px(10.))
                                .text_size(px(10.))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgba(0xcacacabf))
                                .cursor_pointer()
                                .hover(|s| s.text_color(rgba(0xffffffbf)))
                                .on_click(move |_, window, cx| {
                                    this_dismiss.update(cx, |app, cx| {
                                        app.handle_overlay_cmd(dismiss_cmd.clone(), window, cx);
                                    });
                                })
                                .child(label),
                        )
                    })
                    .into_any_element()
            }
            Overlay::ServerSelect { selected } => {
                let servers = self
                    .distro
                    .as_ref()
                    .map(|d| d.servers.clone())
                    .unwrap_or_default();
                let mut list = div()
                    .id("server-select-list")
                    .flex()
                    .flex_col()
                    .items_center()
                    .max_h(relative(0.65))
                    .min_h(relative(0.40))
                    .overflow_y_scroll()
                    .px(px(5.));
                for (idx, server) in servers.iter().enumerate() {
                    let is_selected = server.raw.id == selected;
                    let id = server.raw.id.clone();
                    let this_row = this.clone();
                    let mut row = div()
                        .id(("srv-row", idx))
                        .flex()
                        .items_center()
                        .justify_start()
                        .w(px(375.))
                        .min_h(px(60.))
                        .bg(rgba(0x83838340))
                        .cursor_pointer()
                        .opacity(if is_selected { 1.0 } else { 0.6 })
                        .hover(|s| s.opacity(1.0))
                        .when(idx > 0 && idx < servers.len() - 1, |s| s.my(px(2.5)))
                        .when(idx == 0 && servers.len() > 1, |s| s.mb(px(5.)))
                        .when(idx == servers.len() - 1 && servers.len() > 1, |s| s.mt(px(5.)))
                        .on_click(move |_, _, cx| {
                            this_row.update(cx, |app, cx| {
                                app.overlay = Some(Overlay::ServerSelect { selected: id.clone() });
                                cx.notify();
                            });
                        });
                    if !server.raw.icon.is_empty() {
                        row = row.child(
                            div()
                                .flex_none()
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
                        );
                    }
                    row = row.child(
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .justify_between()
                            .h(px(50.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child(server.raw.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .line_height(px(11.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_left()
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
                                            .px(px(2.))
                                            .rounded(px(2.))
                                            .bg(rgba(0x1f8c0bcc))
                                            .text_size(px(10.))
                                            .line_height(px(12.))
                                            .child(server.raw.minecraft_version.clone()),
                                    )
                                    .child(
                                        div()
                                            .px(px(5.))
                                            .text_size(px(10.))
                                            .line_height(px(12.))
                                            .text_color(c(0x969696))
                                            .child(server.raw.version.clone()),
                                    )
                                    .when(server.raw.main_server, |el| {
                                        el.child(
                                            div()
                                                .ml(px(4.))
                                                .child(img("assets/images/icons/png/star.png").size(px(20.))),
                                        )
                                    }),
                            ),
                    );
                    list = list.child(row);
                }
                let this_confirm = this.clone();
                let sel_id = selected.clone();
                let this_cancel = this.clone();
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .h(relative(0.75))
                    .child(
                        div()
                            .font_family(crate::theme::FONT_MEDIUM)
                            .text_size(px(20.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .mb(px(25.))
                            .child(lang::ejs("overlay.serverSelectHeader", &[])),
                    )
                    .child(list)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .mt(px(25.))
                            .child(
                                div()
                                    .id("srv-confirm")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .min_h(px(21.))
                                    .px(px(8.))
                                    .border_1()
                                    .border_color(gpui::white())
                                    .rounded(px(2.))
                                    .font_family(crate::theme::FONT_MEDIUM)
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .cursor_pointer()
                                    .hover(|s| s.shadow_lg())
                                    .active(|s| s.opacity(0.75))
                                    .on_click(move |_, window, cx| {
                                        let id = sel_id.clone();
                                        this_confirm.update(cx, |app, cx| {
                                            app.confirm_server_selection(id, cx);
                                            let _ = window;
                                        });
                                    })
                                    .child(lang::ejs("overlay.serverSelectConfirm", &[])),
                            )
                            .child(
                                div()
                                    .id("srv-cancel")
                                    .mt(px(4.))
                                    .text_size(px(10.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgba(0xcacacabf))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(rgba(0xffffffbf)))
                                    .on_click(move |_, _, cx| {
                                        this_cancel.update(cx, |app, cx| {
                                            app.overlay = None;
                                            cx.notify();
                                        });
                                    })
                                    .child(lang::ejs("overlay.serverSelectCancel", &[])),
                            ),
                    )
                    .into_any_element()
            }
            Overlay::AccountSelect { selected, after_select } => {
                let accounts: Vec<_> = self
                    .config
                    .authentication_database
                    .values()
                    .cloned()
                    .collect();
                let mut list = div()
                    .id("account-select-list")
                    .flex()
                    .flex_col()
                    .items_center()
                    .max_h(relative(0.65))
                    .min_h(relative(0.40))
                    .overflow_y_scroll()
                    .px(px(5.));
                for (idx, acc) in accounts.iter().enumerate() {
                    let is_selected = acc.uuid == selected;
                    let uuid = acc.uuid.clone();
                    let this_row = this.clone();
                    let head = format!("https://mc-heads.net/head/{}/40", acc.uuid);
                    list = list.child(
                        div()
                            .id(("acc-row", idx))
                            .flex()
                            .items_center()
                            .justify_start()
                            .w(px(250.))
                            .px(px(25.))
                            .py(px(5.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(a(0x7e7e7e, 0.57))
                            .bg(rgba(0x00000040))
                            .opacity(if is_selected { 1.0 } else { 0.6 })
                            .cursor_pointer()
                            .hover(|s| s.opacity(1.0))
                            .my(px(2.5))
                            .on_click(move |_, _, cx| {
                                this_row.update(cx, |app, cx| {
                                    app.overlay = Some(Overlay::AccountSelect {
                                        selected: uuid.clone(),
                                        after_select,
                                    });
                                    cx.notify();
                                });
                            })
                            .child(
                                div()
                                    .size(px(32.))
                                    .overflow_hidden()
                                    .mr(px(10.))
                                    .child(img(head).size_full().object_fit(ObjectFit::Contain)),
                            )
                            .child(
                                div()
                                    .pl(px(10.))
                                    .flex()
                                    .items_center()
                                    .h_full()
                                    .child(acc.display_name.clone()),
                            ),
                    );
                }
                let this_confirm = this.clone();
                let sel_id = selected.clone();
                let this_cancel = this.clone();
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .h(relative(0.75))
                    .child(
                        div()
                            .font_family(crate::theme::FONT_MEDIUM)
                            .text_size(px(20.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .mb(px(25.))
                            .child(lang::ejs("overlay.accountSelectHeader", &[])),
                    )
                    .child(list)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .mt(px(25.))
                            .child(
                                div()
                                    .id("acc-confirm")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .min_h(px(21.))
                                    .px(px(8.))
                                    .border_1()
                                    .border_color(gpui::white())
                                    .rounded(px(2.))
                                    .font_family(crate::theme::FONT_MEDIUM)
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .cursor_pointer()
                                    .hover(|s| s.shadow_lg())
                                    .on_click(move |_, _, cx| {
                                        let id = sel_id.clone();
                                        this_confirm.update(cx, |app, cx| {
                                            app.confirm_account_selection(id, after_select, cx);
                                        });
                                    })
                                    .child(lang::ejs("overlay.accountSelectConfirm", &[])),
                            )
                            .child(
                                div()
                                    .id("acc-cancel")
                                    .mt(px(4.))
                                    .text_size(px(10.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgba(0xcacacabf))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(rgba(0xffffffbf)))
                                    .on_click(move |_, _, cx| {
                                        this_cancel.update(cx, |app, cx| {
                                            app.overlay = None;
                                            cx.notify();
                                        });
                                    })
                                    .child(lang::ejs("overlay.accountSelectCancel", &[])),
                            ),
                    )
                    .into_any_element()
            }
            Overlay::MsLogin { status, error, busy } => {
                let this_cancel = this.clone();
                let this_open = this.clone();
                let this_continue = this.clone();
                let this_focus = this.clone();
                let authorize_url = helios_core::auth::ms_authorize_url(helios_core::auth::DEFAULT_AZURE_CLIENT_ID);
                let mut col = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .w(px(360.))
                    .py(px(15.))
                    .text_center()
                    .child(
                        div()
                            .font_family(crate::theme::FONT_MEDIUM)
                            .text_size(px(20.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(lang::js("index.microsoftLoginTitle", &[])),
                    );
                if busy {
                    col = col
                        .child(
                            div().mt(px(18.)).child(
                                svg()
                                    .data(include_bytes!("../../../assets/svg/spinner_arc.svg").as_slice())
                                    .size(px(26.))
                                    .text_color(gpui::white())
                                    .with_animation(
                                        "ms-spin",
                                        Animation::new(std::time::Duration::from_secs(1)).repeat(),
                                        |svg, delta| {
                                            svg.with_transformation(Transformation::rotate(
                                                gpui::percentage(delta),
                                            ))
                                        },
                                    ),
                            ),
                        )
                        .child(div().mt(px(12.)).text_size(px(12.)).child(status.clone()));
                } else {
                    col = col
                        .child(
                            div()
                                .mt(px(12.))
                                .text_size(px(12.))
                                .child(
                                    "Sign in in your browser, then paste the address you were redirected to (or just the code value).",
                                ),
                        )
                        .child(
                            div()
                                .mt(px(14.))
                                .w(px(320.))
                                .h(px(34.))
                                .px(px(10.))
                                .flex()
                                .items_center()
                                .bg(rgba(0x00000059))
                                .border_1()
                                .border_color(a(0x7e7e7e, 0.57))
                                .rounded(px(3.))
                                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                    this_focus.update(cx, |app, inner| {
                                        let input = app.ms_code_input.clone();
                                        input.update(inner, |inp, icx| inp.focus(window, icx));
                                    });
                                })
                                .child(self.ms_code_input.clone()),
                        );
                    if let Some(err) = &error {
                        col = col.child(
                            div()
                                .mt(px(8.))
                                .w(px(320.))
                                .text_size(px(11.))
                                .text_color(c(0xff1b0c))
                                .child(err.clone()),
                        );
                    }
                    col = col.child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(18.))
                            .mt(px(16.))
                            .child(
                                div()
                                    .id("ms-open-browser")
                                    .text_size(px(11.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgba(0xcacacabf))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(rgba(0xffffffbf)))
                                    .on_click(move |_, _, cx| {
                                        let u = authorize_url.clone();
                                        this_open.update(cx, |_app, _cx| {
                                            crate::app::open_url(&u);
                                        });
                                    })
                                    .child("Open Browser"),
                            )
                            .child(
                                div()
                                    .id("ms-continue")
                                    .px(px(10.))
                                    .py(px(2.))
                                    .border_1()
                                    .border_color(gpui::white())
                                    .rounded(px(2.))
                                    .font_family(crate::theme::FONT_MEDIUM)
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_size(px(12.))
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.85))
                                    .on_click(move |_, _, cx| {
                                        this_continue.update(cx, |app, cx| app.submit_ms_code(cx));
                                    })
                                    .child("Continue"),
                            ),
                    );
                }
                col = col.child(
                    div()
                        .id("ms-cancel")
                        .mt(px(18.))
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgba(0xcacacabf))
                        .cursor_pointer()
                        .hover(|s| s.text_color(rgba(0xffffffbf)))
                        .on_click(move |_, window, cx| {
                            this_cancel.update(cx, |app, cx| {
                                app.handle_overlay_cmd(OverlayCmd::MsCancel, window, cx);
                            });
                        })
                        .child(lang::ejs("loginOptions.cancelButton", &[])),
                );
                col.into_any_element()
            }        };


        Some(
            div()
                .id("overlay-root")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(0x00000080))
                .child(content)
                .into_any_element(),
        )
    }
}

