use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, FontWeight, IntoElement, MouseButton,
    ObjectFit, Render, SharedString, Transformation, Window, div, img,
    linear_color_stop, linear_gradient, percentage, prelude::*, px, relative, rgba, svg,
};
use helios_core::config::{GraphicsMode, ram_to_gb};
use helios_core::lang;

use crate::app::{AccountAfterSelect, LauncherApp, LaunchState, NewsState, Overlay, OverlayCmd, SettingsTab, UpdateStatus, View};
use crate::rich;
use crate::theme::{FONT_BOOK, FONT_MEDIUM, a, c, wa};

const MIN_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 12 12"><rect stroke="currentColor" fill="currentColor" width="10" height="1" x="1" y="6"/></svg>"#;
const MAX_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 12 12"><rect width="9" height="9" x="1.5" y="1.5" fill="none" stroke="currentColor" stroke-width="1.4"/></svg>"#;
const CLOSE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 12 12"><polygon stroke="currentColor" fill="currentColor" fill-rule="evenodd" points="11 1.576 6.583 6 11 10.424 10.424 11 6 6.583 1.576 11 1 10.424 5.417 6 1 1.576 1.576 1 6 5.417 10.424 1"/></svg>"#;

impl LauncherApp {
    pub fn handle_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let k = key.to_ascii_lowercase();
        if k == "f11" {
            window.toggle_fullscreen();
            return;
        }
        if k == "escape" && window.is_fullscreen() {
            window.toggle_fullscreen();
            return;
        }
        match k.as_str() {
            "escape" => {
                if let Some(overlay) = &self.overlay {
                    match overlay {
                        Overlay::MsLogin { .. } => self.cancel_ms_login(cx),
                        Overlay::Alert { .. } => {
                            self.overlay = None;
                            cx.notify();
                        }
                        _ => {
                            self.overlay = None;
                            cx.notify();
                        }
                    }
                } else if self.news_open {
                    self.news_open = false;
                    cx.notify();
                }
            }
            "left" if self.news_open => {
                self.news_prev();
                cx.notify();
            }
            "right" if self.news_open => {
                self.news_next();
                cx.notify();
            }
            "up" if self.view == View::Landing && !self.news_open && self.overlay.is_none() => {
                self.toggle_news(cx);
            }
            "f5" if self.view == View::Settings && self.settings_tab == SettingsTab::Mods => {
                self.refresh_mods_tab(cx);
                cx.notify();
            }
            _ => {}
        }
    }

    pub fn news_prev(&mut self) {
        if let NewsState::Ready(list) = &self.news_state {
            if !list.is_empty() {
                self.news_index = if self.news_index == 0 { list.len() - 1 } else { self.news_index - 1 };
            }
        }
    }

    pub fn news_next(&mut self) {
        if let NewsState::Ready(list) = &self.news_state {
            if !list.is_empty() {
                self.news_index = if self.news_index + 1 >= list.len() { 0 } else { self.news_index + 1 };
            }
        }
    }

    // -----------------------------------------------------------------
    // Frame bar
    // -----------------------------------------------------------------

    pub fn render_frame_bar(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = lang::ejs("app.title", &[]);
        let this_drag = cx.entity();
        div()
            .relative()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .child(div().h(px(2.)).w_full())
            .child(
                div()
                    .h(px(20.))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .when(self.frame_bar_bg, |d| d.bg(rgba(0x00000080)))
                    .child(
                        div()
                            .id("frame-drag")
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                let now = helios_core::util::now_ms();
                                let last = this_drag.update(cx, |app, _| {
                                    let prev = app.last_title_click_ms;
                                    app.last_title_click_ms = now;
                                    prev
                                });
                                if ev.click_count >= 2 || now - last < 500 {
                                    this_drag.update(cx, |app, _| app.last_title_click_ms = 0);
                                    crate::winops::toggle_maximize(window);
                                } else {
                                    crate::winops::start_window_drag(window);
                                }
                            })
                            .child(
                                div()
                                    .px(px(10.))
                                    .font_family(FONT_MEDIUM)
                                    .text_size(px(14.))
                                    .child(title),
                            ),
                    )
                    .child(
                        div()
                            .id("frame-buttons")
                            .flex()
                            .items_center()
                            .h(px(22.))
                            .relative()
                            .top(px(-2.))
                            .right(px(2.))
                            .child(
                                div()
                                    .id("frame-min")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(39.))
                                    .h(px(22.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xbdbdbd6e)))
                                    .active(|s| s.bg(rgba(0x9c9c9c6e)))
                                    .on_click(|_, window, _| window.minimize_window())
                                    .child(svg().size(px(10.)).data(MIN_SVG.as_bytes()).text_color(gpui::white())),
                            )
                            .child(
                                div()
                                    .id("frame-max")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(39.))
                                    .h(px(22.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xbdbdbd6e)))
                                    .active(|s| s.bg(rgba(0x9c9c9c6e)))
                                    .on_click(|_, window, _| crate::winops::toggle_maximize(window))
                                    .child(svg().size(px(10.)).data(MAX_SVG.as_bytes()).text_color(gpui::white())),
                            )
                            .child(
                                div()
                                    .id("frame-close")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(39.))
                                    .h(px(22.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xff35359c)))
                                    .active(|s| s.bg(rgba(0xeb00009c)))
                                    .on_click(|_, window, _| window.remove_window())
                                    .child(svg().size(px(10.)).data(CLOSE_SVG.as_bytes()).text_color(gpui::white())),
                            ),
                    ),
            )
    }
    pub fn render_loading(&self) -> AnyElement {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .relative()
                    .w(px(200.))
                    .h(px(200.))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .data(include_bytes!("../../../assets/svg/spinner_arc.svg").as_slice())
                                    .size(px(200.))
                                    .text_color(gpui::white())
                                    .with_animation(
                                        "loading-rotate",
                                        Animation::new(Duration::from_millis(1100)).repeat(),
                                        |svg, delta| {
                                            svg.with_transformation(Transformation::rotate(percentage(delta)))
                                        },
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                img("assets/images/ArkamonLogo.png")
                                    .size(px(128.))
                                    .rounded(px(16.))
                                    .shadow_lg(),
                            ),
                    ),
            )
            .into_any_element()
    }

    // -----------------------------------------------------------------
    // Views dispatch
    // -----------------------------------------------------------------

    pub fn render_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.view {
            View::Welcome => self.render_welcome(cx),
            View::LoginOptions => self.render_login_options(cx),
            View::LoginMojang => self.render_login_mojang(cx),
            View::LoginOffline => self.render_login_offline(cx),
            View::Waiting => self.render_waiting(),
            View::Landing => self.render_landing(window, cx),
            View::Settings => self.render_settings(window, cx),
        }
    }

    fn render_welcome(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let header = lang::ejs("welcome.welcomeHeader", &[]);
        let desc = lang::ejs("welcome.welcomeDescription", &[]);
        let cta = lang::ejs("welcome.welcomeDescCTA", &[]);
        let btn = lang::ejs("welcome.continueButton", &[]);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000080))
            .child(
                div()
                    .relative()
                    .top(px(-45.))
                    .w(relative(0.5))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(
                        img("assets/images/ArkamonLogo.png")
                            .size(px(148.))
                            .rounded(px(18.))
                            .shadow_lg()
                            .mb(px(28.)),
                    )
                    .child(
                        div()
                            .font_family(FONT_MEDIUM)
                            .text_size(px(20.))
                            .text_center()
                            .mb(px(25.))
                            .child(header),
                    )
                    .child(div().text_size(px(13.)).text_center().child(desc))
                    .child(div().text_size(px(14.)).text_center().mt(px(10.)).child(cta))
                    .child(
                        div()
                            .id("welcome-continue")
                            .mt(px(26.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(14.))
                            .hover(|s| s.opacity(0.85))
                            .on_click(move |_, _, cx| {
                                this.update(cx, |app, cx| {
                                    app.login_cancel_target = None;
                                    app.switch_view(View::LoginOptions, cx);
                                    cx.notify();
                                });
                            })
                            .child(btn)
                            .child(
                                img("assets/images/icons/png/arrow_right.png")
                                    .size(px(20.))
                                    .ml(px(20.)),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_login_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let title = lang::ejs("loginOptions.loginOptionsTitle", &[]);
        let ms_label = lang::ejs("loginOptions.loginWithMicrosoft", &[]);
        let cancel_label = lang::ejs("loginOptions.cancelButton", &[]);
        let has_cancel = self.login_cancel_target.is_some();
        let this_ms = this.clone();
        let this_offline = this.clone();
        let this_cancel = this.clone();
        let cancel_target = self.login_cancel_target;
        let offline_label = lang::ejs("loginOptions.loginWithOffline", &[]);

        let ms_btn = div()
            .id("login-opt-ms")
            .flex()
            .items_center()
            .w(px(256.))
            .h(px(50.))
            .px(px(25.))
            .bg(rgba(0x00000040))
            .border_1()
            .border_color(a(0x7e7e7e, 0.57))
            .rounded(px(3.))
            .cursor_pointer()
            .text_size(px(13.))
            .hover(|s| s.bg(rgba(0x36363640)).opacity(0.9))
            .on_click(move |_, window, cx| {
                this_ms.update(cx, |app, cx| app.start_ms_login(cx));
                let _ = window;
            })
            .child(crate::theme::microsoft_logo(22.))
            .child(ms_label);

        let offline_btn = div()
            .id("login-opt-offline")
            .flex()
            .items_center()
            .w(px(256.))
            .h(px(50.))
            .px(px(25.))
            .bg(rgba(0x00000040))
            .border_1()
            .border_color(a(0x7e7e7e, 0.57))
            .rounded(px(3.))
            .cursor_pointer()
            .text_size(px(13.))
            .hover(|s| s.bg(rgba(0x36363640)).opacity(0.9))
            .on_click(move |_, _, cx| {
                this_offline.update(cx, |app, cx| {
                    app.offline_error = false;
                    if app.login_cancel_target.is_none() {
                        app.login_cancel_target = Some(View::LoginOptions);
                    }
                    app.switch_view(View::LoginOffline, cx);
                    cx.notify();
                });
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(22.))
                    .h(px(22.))
                    .mr(px(6.))
                    .child(img("assets/images/icons/png/profile.png").size(px(20.))),
            )
            .child(offline_label);

        div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000080))
            .child(
                div()
                    .relative()
                    .top(px(-26.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .mb(px(12.))
                            .child(title),
                    )
                    .child(ms_btn)
                    .child(div().h(px(10.)))
                    .child(offline_btn)
                    .when(has_cancel, |el| {
                        el.child(
                            div()
                                .id("login-opt-cancel")
                                .absolute()
                                .top(px(176.))
                                .text_size(px(16.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(0xd3d3d3))
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.8))
                                .on_click(move |_, _, cx| {
                                    this_cancel.update(cx, |app, cx| {
                                        app.view = cancel_target.unwrap_or(View::Landing);
                                        cx.notify();
                                    });
                                })
                                .child(cancel_label),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_waiting(&mut self) -> AnyElement {
        let text = lang::ejs("waiting.waitingText", &[]);
        div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000080))
            .child(
                div()
                    .relative()
                    .w(px(160.))
                    .h(px(180.))
                    .child(
                        svg()
                            .data(include_bytes!("../../../assets/svg/waiting_spinner.svg").as_slice())
                            .size(px(160.))
                            .text_color(gpui::white())
                            .with_animation(
                                "wait-a",
                                Animation::new(Duration::from_millis(750)).repeat(),
                                |s, delta| s.with_transformation(Transformation::rotate(percentage(delta))),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::BOLD)
                                    .mt(px(160.))
                                    .child(text),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_login_offline(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let subheader = lang::ejs("loginOffline.subheader", &[]);
        let app_name = lang::ejs("app.title", &[]);
        let disc1 = lang::ejs("loginOffline.disclaimer1", &[]);
        let disc2 = lang::ejs("loginOffline.disclaimer2", &[("appName", &app_name)]);
        let name = self.offline_input.read(cx).text();
        let can_submit = !name.trim().is_empty();
        let show_cancel = self.login_cancel_target.is_some();
        let this_submit = this.clone();
        let this_focus = this.clone();
        let this_cancel = this.clone();
        let this_name_focus = this.clone();
        let error_text = if self.offline_error {
            lang::js("loginOffline.invalidUsername", &[])
        } else {
            String::new()
        };

        let field = div()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .mb(px(13.))
            .child(
                img("assets/images/icons/png/profile.png")
                    .size(px(20.))
                    .mb(px(4.)),
            )
            .child(
                div()
                    .w(px(250.))
                    .border_t_1()
                    .border_color(if self.offline_error { c(0xff1b0c) } else { gpui::white() })
                    .pb(px(6.))
                    .pt(px(6.))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        this_focus.update(cx, |app, inner| {
                            let input = app.offline_input.clone();
                            input.update(inner, |inp, icx| inp.focus(window, icx));
                        });
                    })
                    .child(self.offline_input.clone()),
            )
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(11.))
                    .font_family(FONT_MEDIUM)
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(0xff1b0c))
                    .child(error_text),
            );

        let submit_btn = div()
            .id("offline-submit")
            .mt(px(10.))
            .px(px(5.))
            .py(px(15.))
            .flex()
            .items_center()
            .font_weight(FontWeight::BOLD)
            .text_size(px(13.))
            .cursor_pointer()
            .when(can_submit, |d| d.hover(|s| s.opacity(0.85)))
            .when(!can_submit, |d| d.text_color(wa(0.75)))
            .on_click(move |_, _, cx| {
                if can_submit {
                    this_submit.update(cx, |app, cx| app.submit_offline_login(cx));
                }
            })
            .child(lang::ejs("loginOffline.buttonText", &[]))
            .child(
                img("assets/images/icons/png/arrow_right.png")
                    .size(px(20.))
                    .ml(px(18.))
                    .opacity(if can_submit { 1.0 } else { 0.55 }),
            );

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000080))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(
                        img("assets/images/ArkamonLogo.png")
                            .size(px(148.))
                            .rounded(px(18.))
                            .shadow_lg()
                            .mb(px(20.)),
                    )
                    .child(
                        div()
                            .font_family(FONT_MEDIUM)
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .mb(px(25.))
                            .child(subheader),
                    )
                    .child(field)
                    .child(submit_btn)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .mt(px(10.))
                            .child(
                                div()
                                    .max_w(px(280.))
                                    .text_size(px(8.))
                                    .text_color(c(0x848484))
                                    .font_weight(FontWeight::BOLD)
                                    .text_center()
                                    .child(disc1),
                            )
                            .child(
                                div()
                                    .mt(px(3.))
                                    .text_size(px(7.))
                                    .text_color(c(0x848484))
                                    .font_weight(FontWeight::BOLD)
                                    .text_center()
                                    .child(disc2),
                            ),
                    ),
            );
        if show_cancel {
            let target = self.login_cancel_target;
            root = root.child(
                div()
                    .id("offline-cancel")
                    .absolute()
                    .top(px(24.))
                    .right(px(40.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .on_click(move |_, _, cx| {
                        this_cancel.update(cx, |app, cx| {
                            app.view = target.unwrap_or(View::LoginOptions);
                            app.offline_error = false;
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .size(px(30.))
                            .rounded(px(50.))
                            .border_1()
                            .border_color(gpui::white())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(15.))
                            .child("X"),
                    )
                    .child(
                        div()
                            .mt(px(5.))
                            .text_size(px(13.))
                            .child(lang::ejs("login.loginCancelText", &[])),
                    ),
            );
        }
        let _ = this_name_focus;
        root.into_any_element()
    }
    fn render_login_mojang(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let subheader = lang::ejs("login.loginSubheader", &[]);
        let forgot_text = lang::ejs("login.loginForgotPasswordText", &[]);
        let forgot_link = lang::ejs("login.loginForgotPasswordLink", &[]);
        let remember_text = lang::ejs("login.loginRememberMeText", &[]);
        let need_text = lang::ejs("login.loginNeedAccountText", &[]);
        let need_link = lang::ejs("login.loginNeedAccountLink", &[]);
        let disc1 = lang::ejs("login.loginPasswordDisclaimer1", &[]);
        let app_name = lang::ejs("app.title", &[]);
        let disc2 = lang::ejs("login.loginPasswordDisclaimer2", &[("appName", &app_name)]);

        let username = self.username_input.read(cx).text();
        let password = self.password_input.read(cx).text();
        let login_enabled = !username.trim().is_empty() && !password.is_empty() && !self.login_loading;
        let btn_label = if self.login_loading {
            lang::js("login.loggingIn", &[])
        } else {
            lang::js("login.login", &[])
        };
        let show_cancel = self.login_cancel_target.is_some();

        let this_submit = this.clone();
        let this_remember = this.clone();
        let this_cancel = this.clone();
        let this_user = this.clone();
        let this_pass = this.clone();

        let field_username = div()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .mb(px(20.))
            .child(
                div()
                    .absolute()
                    .top(px(7.))
                    .right(px(0.))
                    .text_size(px(8.))
                    .font_family(FONT_MEDIUM)
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(0xff1b0c))
                    .when(self.username_error, |d| d.opacity(1.0))
                    .when(!self.username_error, |d| d.opacity(0.0))
                    .child(lang::ejs("login.loginEmailError", &[])),
            )
            .child(
                img("assets/images/icons/png/profile.png")
                    .size(px(20.))
                    .mb(px(4.)),
            )
            .child(
                div()
                    .w(px(250.))
                    .border_t_1()
                    .border_color(gpui::white())
                    .pb(px(6.))
                    .pt(px(6.))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        this_user.update(cx, |app, cx| {
                            app.username_input.update(cx, |inp, cx| inp.focus(window, cx));
                            cx.notify();
                        });
                    })
                    .child(self.username_input.clone()),
            );

        let field_password = div()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .mb(px(13.))
            .child(
                div()
                    .absolute()
                    .top(px(7.))
                    .right(px(0.))
                    .text_size(px(8.))
                    .font_family(FONT_MEDIUM)
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(0xff1b0c))
                    .when(self.password_error, |d| d.opacity(1.0))
                    .when(!self.password_error, |d| d.opacity(0.0))
                    .child(lang::ejs("login.loginPasswordError", &[])),
            )
            .child(
                img("assets/images/icons/png/lock.png")
                    .size(px(20.))
                    .mb(px(4.)),
            )
            .child(
                div()
                    .w(px(250.))
                    .border_t_1()
                    .border_color(gpui::white())
                    .pb(px(6.))
                    .pt(px(6.))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        this_pass.update(cx, |app, cx| {
                            app.password_input.update(cx, |inp, cx| inp.focus(window, cx));
                            cx.notify();
                        });
                    })
                    .child(self.password_input.clone()),
            );

        let forgot = {
            let link = forgot_link.clone();
            div()
                .id("forgot-link")
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(c(0x848484))
                .cursor_pointer()
                .hover(|s| s.text_color(c(0xa2a2a2)))
                .on_click(move |_, _, _cx| {
                    crate::app::open_url(&link);
                })
                .child(forgot_text)
        };

        let remember = div()
            .id("remember-toggle")
            .flex()
            .items_center()
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                this_remember.update(cx, |app, cx| {
                    app.remember_me = !app.remember_me;
                    cx.notify();
                });
            })
            .child(
                div()
                    .mr(px(8.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(0x848484))
                    .child(remember_text),
            )
            .child(
                div()
                    .relative()
                    .size(px(12.))
                    .border_1()
                    .border_color(c(0xa2a2a2))
                    .rounded(px(1.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(self.remember_me, |d| {
                        d.child(
                            div()
                                .text_size(px(10.))
                                .line_height(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(0xa2a2a2))
                                .child("✓"),
                        )
                    }),
            );

        let login_btn = div()
            .id("login-submit")
            .mt(px(10.))
            .px(px(5.))
            .py(px(15.))
            .flex()
            .items_center()
            .font_weight(FontWeight::BOLD)
            .text_size(px(13.))
            .cursor_pointer()
            .when(login_enabled, |d| d.hover(|s| s.opacity(0.85)))
            .when(!login_enabled, |d| d.text_color(wa(0.75)))
            .on_click(move |_, _, cx| {
                if login_enabled {
                    this_submit.update(cx, |app, cx| app.submit_mojang_login(cx));
                }
            })
            .child(btn_label)
            .when(!self.login_loading, |d| {
                d.child(
                    img("assets/images/icons/png/arrow_right.png")
                        .size(px(20.))
                        .ml(px(18.))
                        .opacity(if login_enabled { 1.0 } else { 0.55 }),
                )
            })
            .when(self.login_loading, |d| {
                d.child(
                    svg()
                        .data(include_bytes!("../../../assets/svg/spinner_arc.svg").as_slice())
                        .size(px(16.))
                        .ml(px(18.))
                        .text_color(gpui::white())
                        .with_animation(
                            "login-spin",
                            Animation::new(Duration::from_secs(1)).repeat(),
                            |s, delta| s.with_transformation(Transformation::rotate(percentage(delta))),
                        ),
                )
            });

        let mut col = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(
                img("assets/images/ArkamonLogo.png")
                    .size(px(148.))
                            .rounded(px(18.))
                            .shadow_lg()
                            .mb(px(20.)),
            )
            .child(
                div()
                    .font_family(FONT_MEDIUM)
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .mb(px(25.))
                    .child(subheader),
            )
            .child(field_username)
            .child(field_password)
            .child(
                div()
                    .w(px(250.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(forgot)
                    .child(remember),
            )
            .child(login_btn)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .mt(px(10.))
                    .child({
                        let link = need_link.clone();
                        div()
                            .id("need-account")
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(0x848484))
                            .cursor_pointer()
                            .hover(|s| s.text_color(c(0xa2a2a2)))
                            .mb(px(5.))
                            .on_click(move |_, _, _| crate::app::open_url(&link))
                            .child(need_text)
                    })
                    .child(
                        div()
                            .text_size(px(7.))
                            .text_color(c(0x848484))
                            .font_weight(FontWeight::BOLD)
                            .text_center()
                            .child(disc1),
                    )
                    .child(
                        div()
                            .text_size(px(7.))
                            .text_color(c(0x848484))
                            .font_weight(FontWeight::BOLD)
                            .text_center()
                            .child(disc2),
                    ),
            );

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000080))
            .child(col);
        if show_cancel {
            let target = self.login_cancel_target;
            root = root.child(
                div()
                    .id("login-cancel")
                    .absolute()
                    .top(px(24.))
                    .right(px(40.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .on_click(move |_, _, cx| {
                        this_cancel.update(cx, |app, cx| {
                            app.view = target.unwrap_or(View::LoginOptions);
                            app.username_error = false;
                            app.password_error = false;
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .size(px(30.))
                            .rounded(px(50.))
                            .border_1()
                            .border_color(gpui::white())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(15.))
                            .child("X"),
                    )
                    .child(
                        div()
                            .mt(px(5.))
                            .text_size(px(13.))
                            .child(lang::ejs("login.loginCancelText", &[])),
                    ),
            );
        }
        root.into_any_element()
    }

    // -----------------------------------------------------------------
    // Landing
    // -----------------------------------------------------------------

    /// "Graphics" HUD card: LIGHT / COMPLETE segmented control styled like
    /// the rest of the launcher (translucent black surface, white selection,
    /// gray secondary text). Light loads only the required (essential) mods;
    /// Complete loads every mod in the distribution.
    fn render_graphics_mode_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let mode = self.config.graphics_mode;
        let leve_selected = mode == GraphicsMode::Leve;
        let completo_selected = mode == GraphicsMode::Completo;
        let this_leve = cx.entity();
        let this_completo = cx.entity();
        let unselected_text = c(0x9a9a9a);

        let leve_btn = div()
            .id("gfx-leve")
            .flex()
            .items_center()
            .justify_center()
            .h(px(30.))
            .w(px(130.))
            .rounded(px(3.))
            .cursor_pointer()
            .when(leve_selected, |d| d.bg(gpui::white()).text_color(gpui::black()))
            .when(!leve_selected, |d| {
                d.text_color(unselected_text)
                    .hover(|s| s.bg(wa(0.08)).text_color(c(0xd3d3d3)))
            })
            .on_click(move |_, _, cx| {
                this_leve.update(cx, |app, cx| {
                    app.set_graphics_mode(GraphicsMode::Leve, cx);
                });
            })
            .child(
                svg()
                    .data(include_bytes!("../../../assets/svg/leaf.svg").as_slice())
                    .size(px(14.))
                    .text_color(if leve_selected { gpui::black() } else { unselected_text }),
            )
            .child(
                div()
                    .ml(px(6.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .child(lang::ejs("landing.graphicsLeve", &[])),
            );

        let completo_btn = div()
            .id("gfx-completo")
            .flex()
            .items_center()
            .justify_center()
            .h(px(30.))
            .w(px(130.))
            .rounded(px(3.))
            .cursor_pointer()
            .when(completo_selected, |d| d.bg(gpui::white()).text_color(gpui::black()))
            .when(!completo_selected, |d| {
                d.text_color(unselected_text)
                    .hover(|s| s.bg(wa(0.08)).text_color(c(0xd3d3d3)))
            })
            .on_click(move |_, _, cx| {
                this_completo.update(cx, |app, cx| {
                    app.set_graphics_mode(GraphicsMode::Completo, cx);
                });
            })
            .child(
                svg()
                    .data(include_bytes!("../../../assets/svg/sparkles.svg").as_slice())
                    .size(px(14.))
                    .text_color(if completo_selected { gpui::black() } else { unselected_text }),
            )
            .child(
                div()
                    .ml(px(6.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .child(lang::ejs("landing.graphicsCompleto", &[])),
            );

        let desc = if leve_selected {
            lang::ejs("landing.graphicsLeveDesc", &[])
        } else {
            lang::ejs("landing.graphicsCompletoDesc", &[])
        };

        div()
            .id("gfx-panel")
            .w(px(292.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(4.))
            .bg(rgba(0x000000a8))
            .border_1()
            .border_color(wa(0.12))
            .shadow_lg()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(2.))
                    .text_size(px(9.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(wa(0.85))
                    .child(lang::ejs("landing.graphicsTitle", &[])),
            )
            .child(
                div()
                    .mt(px(7.))
                    .p(px(2.))
                    .rounded(px(4.))
                    .bg(rgba(0x00000073))
                    .border_1()
                    .border_color(wa(0.14))
                    .flex()
                    .items_center()
                    .child(leve_btn)
                    .child(div().w(px(2.)))
                    .child(completo_btn),
            )
            .child(
                div()
                    .mt(px(8.))
                    .px(px(2.))
                    .text_size(px(11.))
                    .text_color(c(0x9a9a9a))
                    .child(desc),
            )
            .into_any_element()
    }

    fn render_landing(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let server = self.current_server();
        let account = self.selected_account();
        let update_available = matches!(self.settings.update, UpdateStatus::Available { .. });
        let settings_urls = (
            lang::ejs("landing.mediaGitHubURL", &[]),
            lang::ejs("landing.mediaXURL", &[]),
            lang::ejs("landing.mediaInstagramURL", &[]),
            lang::ejs("landing.mediaYouTubeURL", &[]),
            lang::ejs("landing.mediaDiscordURL", &[]),
        );

        // --- left seal ---
        let mut seal = div()
            .id("seal")
            .relative()
            .w(px(80.))
            .h(px(80.))
            .mt(px(45.))
            .child(
                img("assets/images/ArkamonLogo.png")
                    .size(px(80.))
                    .shadow_lg(),
            );
        if update_available {
            let this_seal = this.clone();
            seal = seal.cursor_pointer().on_click(move |_, _, cx| {
                this_seal.update(cx, |app, cx| {
                    app.settings_tab = SettingsTab::Updates;
                    app.switch_view(View::Settings, cx);
                    cx.notify();
                });
            });
        }
        let left = div()
            .w(relative(0.15))
            .h_full()
            .flex()
            .justify_end()
            .child(seal);

        // --- right user + media ---
        let username = account
            .as_ref()
            .map(|a| a.display_name.clone())
            .unwrap_or_else(|| lang::js("landing.selectedAccount.noAccountSelected", &[]));
        let this_avatar = this.clone();
        let mut avatar = div()
            .id("avatar")
            .relative()
            .size(px(70.))
            .flex_none()
            .rounded(px(50.))
            .border_2()
            .border_color(c(0xcad7e1))
            .bg(rgba(0x01020180))
            .shadow_lg()
            .overflow_hidden();
        if let Some(acc) = &account {
            if !acc.uuid.is_empty() {
                // mc-heads body renders are 180x432; size explicitly so the full
                // body is letterboxed inside the 70px circle like CSS contain.
                avatar = avatar.child(
                    div().size_full().flex().items_center().justify_center().child(
                        img(format!("https://mc-heads.net/body/{}/right", acc.uuid))
                            .w(px(29.2))
                            .h(px(70.)),
                    ),
                );
            }
        }
        avatar = avatar.child(
            div()
                .id("avatar-edit")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(px(50.))
                .bg(rgba(0x00000059))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .opacity(0.0)
                .hover(|s| s.opacity(1.0))
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    this_avatar.update(cx, |app, cx| {
                        app.settings_tab = SettingsTab::Account;
                        app.switch_view(View::Settings, cx);
                        cx.notify();
                    });
                })
                .child(lang::ejs("landing.usernameEditButton", &[])),
        );

        let this_settings = this.clone();
        let settings_btn = div()
            .id("landing-settings")
            .group("settingsgrp")
            .relative()
            .h(px(27.))
            .w(px(36.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                this_settings.update(cx, |app, cx| {
                    app.save_settings_values(cx);
                    app.switch_view(View::Settings, cx);
                    cx.notify();
                });
            })
            .child(
                img("assets/images/icons/png/settings.png")
                    .size(px(16.))
                    .group_hover("settingsgrp", |s| s.opacity(0.75)),
            )
            .child(
                div()
                    .invisible()
                    .group_hover("settingsgrp", |s| s.visible())
                    .absolute()
                    .right(px(38.))
                    .w(px(75.))
                    .h(px(20.))
                    .rounded(px(4.))
                    .bg(rgba(0x000000bf))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .child(lang::ejs("landing.settingsTooltip", &[])),
            );

        let media_link = |svg_path: &'static str, url: String, id: &'static str, group: &'static str| {
            let url2 = url.clone();
            div()
                .group(group)
                .h(px(27.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id(id)
                        .cursor_pointer()
                        .when(url.starts_with("http"), |d| {
                            d.on_click(move |_, _, _| crate::app::open_url(&url2))
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(27.))
                                .child(
                                    img(svg_path)
                                        .size(px(16.))
                                        .group_hover(group, |s| s.opacity(0.75)),
                                ),
                        ),
                )
        };

        let media = div()
            .mt(px(25.))
            .w(px(70.))
            .flex()
            .flex_col()
            .items_center()
            .child(settings_btn)
            .child(div().h(px(1.)).w(px(14.)).bg(gpui::white()).my(px(10.)))
            .child(media_link("assets/images/icons/png/link.png", settings_urls.0, "media-gh", "media-gh-g"))
            .child(media_link("assets/images/icons/png/x.png", settings_urls.1, "media-x", "media-x-g"))
            .child(media_link("assets/images/icons/png/instagram.png", settings_urls.2, "media-ig", "media-ig-g"))
            .child(media_link("assets/images/icons/png/youtube.png", settings_urls.3, "media-yt", "media-yt-g"))
            .child(media_link("assets/images/icons/png/discord.png", settings_urls.4, "media-dc", "media-dc-g"));

        let right = div()
            .w(relative(0.15))
            .h_full()
            .flex()
            .justify_start()
            .child(
                div()
                    .relative()
                    .top(px(50.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(avatar)
                            .child(
                                div()
                                    .absolute()
                                    .right(px(95.))
                                    .top_0()
                                    .h(px(70.))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .min_w(px(135.))
                                            .text_size(px(12.))
                                            .font_weight(gpui::FontWeight(900.0))
                                            .text_right()
                                            .child(username),
                                    ),
                            ),
                    )
                    .child(media),
            );

        // --- lower bar ---
        let (p_label, p_val) = match self.server_players {
            Some((online, max)) => (
                lang::js("landing.serverStatus.players", &[]),
                format!("{}/{}", online, max),
            ),
            None => (
                lang::js("landing.serverStatus.server", &[]),
                lang::js("landing.serverStatus.offline", &[]),
            ),
        };

        let this_mojang = this.clone();
        let mojang_color = helios_core::mojang::status_to_hex(&self.mojang_overall);
        let mut mojang_wrap = div()
            .id("mojang-wrap")
            .relative()
            .flex()
            .items_center()
            .on_hover(move |hovered, _, cx| {
                let hovered = *hovered;
                this_mojang.update(cx, |app, cx| {
                    if app.mojang_hover != hovered {
                        app.mojang_hover = hovered;
                        cx.notify();
                    }
                });
            })
            .child(
                div()
                    .text_size(px(9.))
                    .font_weight(FontWeight::BOLD)
                    .child(lang::ejs("landing.mojangStatus", &[])),
            )
            .child(
                div()
                    .ml(px(15.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .child(div().size(px(11.)).rounded(px(50.)).bg(c(mojang_color))),
            );
        if self.mojang_hover {
            let mut ess = div().flex().flex_col();
            let mut non_ess = div().flex().flex_col();
            for s in &self.mojang_statuses {
                let row = div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .mr(px(10.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(16.))
                            .child(
                                div()
                                    .size(px(7.))
                                    .rounded(px(50.))
                                    .bg(c(helios_core::mojang::status_to_hex(&s.status))),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(10.))
                            .line_height(px(13.))
                            .py(px(6.))
                            .whitespace_normal()
                            .child(s.name.clone()),
                    );
                if s.essential {
                    ess = ess.child(row);
                } else {
                    non_ess = non_ess.child(row);
                }
            }
            mojang_wrap = mojang_wrap.child(
                div()
                    .absolute()
                    .bottom(px(38.))
                    .left(px(114.))
                    .w(px(165.))
                    .min_h(px(150.))
                    .px(px(10.))
                    .py(px(5.))
                    .bg(rgba(0x000000bf))
                    .rounded(px(4.))
                    .shadow_lg()
                    .font_family(FONT_MEDIUM)
                    .text_size(px(12.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .mb(px(5.))
                            .child(lang::ejs("landing.mojangStatusTooltipTitle", &[])),
                    )
                    .child(ess)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .my(px(10.))
                            .child(div().h(px(1.)).flex_1().bg(gpui::white()))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .px(px(3.))
                                    .text_center()
                                    .child(lang::ejs("landing.mojangStatusNETitle", &[]).replace("&nbsp;", " ")),
                            )
                            .child(div().h(px(1.)).flex_1().bg(gpui::white())),
                    )
                    .child(non_ess),
            );
        }

        let lower_left = div()
            .relative()
            .h_full()
            .w(relative(0.33))
            .flex()
            .items_start()
            .justify_center()
            .child(
                div()
                    .relative()
                    .top(px(25.))
                    .ml(px(50.))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w(px(120.))
                            .child(
                                div()
                                    .text_size(px(9.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(p_label),
                            )
                            .child(
                                div()
                                    .ml(px(10.))
                                    .text_size(px(8.))
                                    .font_weight(gpui::FontWeight(900.0))
                                    .text_color(c(0x949494))
                                    .child(p_val),
                            ),
                    ),
            );

        let this_news = this.clone();
        let news_center = div()
            .relative()
            .h_full()
            .w(relative(0.34))
            .flex()
            .justify_center()
            .child(
                div()
                    .id("news-btn")
                    .relative()
                    .top(px(6.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .on_click(move |_, _, cx| {
                        this_news.update(cx, |app, cx| app.toggle_news(cx));
                    })
                    .child(
                        div()
                            .relative()
                            .child(img("assets/images/icons/png/arrow.png").size(px(20.)))
                            .when(self.news_alert, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .right(px(-3.))
                                        .top(px(4.))
                                        .size(px(5.))
                                        .rounded(px(50.))
                                        .bg(gpui::red()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight(900.0))
                            .line_height(px(30.))
                            .child(lang::ejs("landing.newsButton", &[])),
                    ),
            );

        // launch area
        let launch_right_inner: AnyElement = match &self.launch {
            LaunchState::Idle => {
                let this_play = this.clone();
                let this_sel = this.clone();
                let sel_label = match &server {
                    Some(s) => format!("• {}", s.raw.name),
                    None => format!("• {}", lang::js("landing.selectedServer.loading", &[])),
                };
                let mut content = div().flex().items_center().child(
                    div()
                        .id("launch-btn")
                        .text_size(px(20.))
                        .font_weight(gpui::FontWeight(900.0))
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.85))
                        .on_click(move |_, _, cx| {
                            this_play.update(cx, |app, cx| app.begin_launch(cx));
                        })
                        .child(lang::ejs("landing.launchButton", &[])),
                );
                content = content.child(
                    div()
                        .h(px(25.))
                        .w(px(2.))
                        .bg(rgba(0x6b6969b3))
                        .ml(px(20.))
                        .mr(px(20.)),
                );
                content = content.child(
                    div()
                        .id("server-select-btn")
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.85))
                        .on_click(move |_, _, cx| {
                            this_sel.update(cx, |app, cx| {
                                if let Some(d) = app.distro.clone() {
                                    let selected = app
                                        .config
                                        .selected_server
                                        .clone()
                                        .filter(|id| d.server_by_id(id).is_some())
                                        .or_else(|| d.main_server().map(|s| s.raw.id.clone()))
                                        .unwrap_or_default();
                                    app.overlay = Some(Overlay::ServerSelect { selected });
                                    cx.notify();
                                }
                            });
                        })
                        .child(sel_label),
                );
                content.into_any_element()
            }
            LaunchState::Running { .. } => {
                let sel_label = match &server {
                    Some(s) => format!("• {}", s.raw.name),
                    None => format!("• {}", lang::js("landing.selectedServer.loading", &[])),
                };
                let mut content = div().flex().items_center().child(
                    div()
                        .id("launch-running")
                        .flex()
                        .items_center()
                        .child(
                            svg()
                                .data(include_bytes!("../../../assets/svg/spinner_arc.svg").as_slice())
                                .size(px(16.))
                                .text_color(gpui::white())
                                .with_animation(
                                    "run-spin",
                                    Animation::new(std::time::Duration::from_secs(1)).repeat(),
                                    |svg, delta| {
                                        svg.with_transformation(Transformation::rotate(
                                            gpui::percentage(delta),
                                        ))
                                    },
                                ),
                        )
                        .child(
                            div()
                                .ml(px(10.))
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child(lang::ejs("landing.runningLabel", &[])),
                        ),
                );
                content = content.child(
                    div()
                        .h(px(25.))
                        .w(px(2.))
                        .bg(rgba(0x6b6969b3))
                        .ml(px(20.))
                        .mr(px(20.)),
                );
                content = content.child(
                    div()
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .child(sel_label),
                );
                content.into_any_element()
            }
            LaunchState::Busy { percent, detail } => {
                let label = lang::js("landing.selectedServer.noSelection", &[]);
                let _ = label;
                div()
                    .flex()
                    .items_center()
                    .max_w(px(266.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(gpui::FontWeight(900.0))
                            .min_w(px(53.2))
                            .max_w(px(53.2))
                            .text_right()
                            .child(format!("{}%", percent)),
                    )
                    .child(
                        div()
                            .h(px(25.))
                            .w(px(2.))
                            .bg(rgba(0x6b6969b3))
                            .ml(px(20.))
                            .mr(px(20.)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .justify_center()
                            .w(px(171.))
                            .child(
                                div()
                                    .h(px(3.))
                                    .w_full()
                                    .bg(rgba(0xffffff33))
                                    .child(
                                        div()
                                            .h(px(3.))
                                            .w(relative((*percent as f32 / 100.0).clamp(0.0, 1.0)))
                                            .bg(gpui::white()),
                                    ),
                            )
                            .child(
                                div()
                                    .mt(px(2.))
                                    .text_size(px(11.))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(detail.clone()),
                            ),
                    )
                    .into_any_element()
            }
        };
        let lower_right = div()
            .relative()
            .h_full()
            .w(relative(0.33))
            .flex()
            .child(div().relative().top(px(25.)).child(launch_right_inner));

        let landing_mut = div()
            .id("landing")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .when(self.news_open, |d| d.bg(rgba(0x00000080)))
            .when(!self.news_open, |d| {
                d.child(
                    div()
                        .relative()
                        .h(relative(0.77))
                        .w_full()
                        .flex()
                        .child(left)
                        .child(
                            div()
                                .w(relative(0.70))
                                .h_full()
                                .flex()
                                .flex_col()
                                .justify_end()
                                .items_start()
                                .pl(px(6.))
                                .pb(px(10.))
                                .child(self.render_graphics_mode_panel(cx)),
                        )
                        .child(right),
                )
                .child(
                    div()
                        .h(relative(0.23))
                        .w_full()
                        .flex()
                        .bg(linear_gradient(
                            0.0,
                            linear_color_stop(rgba(0x000000bf), 0.0),
                            linear_color_stop(rgba(0x00000000), 1.0),
                        ))
                        .child(lower_left)
                        .child(news_center)
                        .child(lower_right),
                )
            });

        if self.news_open {
            let news_panel = self.render_news_panel(cx);
            landing_mut
                .child(div().absolute().top_0().left_0().size_full().child(news_panel))
                .into_any_element()
        } else {
            landing_mut.into_any_element()
        }
    }

    fn render_news_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let this_close = cx.entity();
        let body: AnyElement = match &self.news_state {
            NewsState::Idle | NewsState::Loading => {
                let this_retry = this.clone();
                let _ = this_retry;
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(20.))
                            .child(lang::ejs("landing.newsErrorLoadSpan", &[])),
                    )
                    .into_any_element()
            }
            NewsState::Failed => {
                let this_retry = this.clone();
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(20.))
                            .child(lang::ejs("landing.newsErrorFailedSpan", &[])),
                    )
                    .child(
                        div()
                            .id("news-retry")
                            .mt(px(6.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .on_click(move |_, _, cx| {
                                this_retry.update(cx, |app, cx| app.news_retry(cx));
                            })
                            .child(lang::ejs("landing.newsErrorRetryButton", &[])),
                    )
                    .into_any_element()
            }
            NewsState::None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(20.))
                        .child(lang::ejs("landing.newsErrorNoneSpan", &[])),
                )
                .into_any_element(),
            NewsState::Ready(list) => {
                let count = list.len();
                let idx = self.news_index.min(count.saturating_sub(1));
                let article = &list[idx];
                let this_prev = this.clone();
                let this_next = this.clone();
                let this_title = this.clone();
                let link_for_title = article.link.clone();
                let comments_link = article.comments_link.clone();
                let status = lang::ejs(
                    "landing.newsNavigationStatus",
                    &[("currentPage", &(idx + 1).to_string()), ("totalPages", &count.to_string())],
                );
                let items = rich::parse_html(&article.content);
                let on_link: Rc<dyn Fn(&str, &mut Window, &mut App)> = Rc::new(|href, _w, _cx| {
                    crate::app::open_url(href);
                });
                let content_el = rich::render_rich(&items, 12.0, gpui::white(), Some(px(560.)), on_link);

                let left_col = div()
                    .w(px(234.))
                    .h_full()
                    .pt(px(15.))
                    .pb(px(15.))
                    .pl(px(45.))
                    .pr(px(15.))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .relative()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .child(
                                div()
                                    .id("news-title")
                                    .max_w(relative(0.9))
                                    .cursor_pointer()
                                    .text_right()
                                    .text_size(px(18.))
                                    .font_family(FONT_MEDIUM)
                                    .font_weight(FontWeight::BOLD)
                                    .hover(|s| s.opacity(0.85))
                                    .on_click(move |_, _, cx| {
                                        let l = link_for_title.clone();
                                        this_title.update(cx, |_app, _cx| {
                                            if l.starts_with("http") {
                                                crate::app::open_url(&l);
                                            }
                                        });
                                    })
                                    .child(article.title.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .mt(px(5.))
                                    .child(
                                        div()
                                            .px(px(5.))
                                            .rounded(px(2.))
                                            .bg(gpui::white())
                                            .text_color(gpui::black())
                                            .text_size(px(10.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(article.date.clone()),
                                    )
                                    .when(!article.author.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .mt(px(5.))
                                                .px(px(5.))
                                                .rounded(px(2.))
                                                .bg(c(0xa02d2a))
                                                .text_size(px(10.))
                                                .font_weight(FontWeight::BOLD)
                                                .child(format!("by {}", article.author)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("news-comments")
                                            .mt(px(5.))
                                            .text_size(px(10.))
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(c(0xe0e0e0)))
                                            .on_click(move |_, _, _| {
                                                if comments_link.starts_with("http") {
                                                    crate::app::open_url(&comments_link);
                                                }
                                            })
                                            .child(article.comments.clone()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(px(4.))
                            .right(px(0.))
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .id("news-prev")
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .on_click(move |_, _, cx| {
                                        this_prev.update(cx, |app, cx| {
                                            app.news_prev();
                                            cx.notify();
                                        });
                                    })
                                    .child(img("assets/images/icons/png/arrow_left.png").size(px(20.))),
                            )
                            .child(
                                div()
                                    .mx(px(15.))
                                    .text_size(px(12.))
                                    .child(status),
                            )
                            .child(
                                div()
                                    .id("news-next")
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .on_click(move |_, _, cx| {
                                        this_next.update(cx, |app, cx| {
                                            app.news_next();
                                            cx.notify();
                                        });
                                    })
                                    .child(img("assets/images/icons/png/arrow_right.png").size(px(20.))),
                            ),
                    );

                div()
                    .flex()
                    .w_full()
                    .h(relative(0.82))
                    .child(left_col)
                    .child(
                        div()
                            .id("news-scroll")
                            .flex_1()
                            .h_full()
                            .ml(px(25.))
                            .overflow_y_scroll()
                            .px(px(15.))
                            .child(
                                div()
                                    .pt(px(15.))
                                    .pb(px(30.))
                                    .w(relative(0.82))
                                    .child(content_el),
                            ),
                    )
                    .into_any_element()
            }
        };

        div()
            .size_full()
            .flex()
            .items_end()
            .justify_center()
            .child(
                div()
                    .id("news-panel")
                    .relative()
                    .w_full()
                    .h_full()
                    .with_animation(
                        "news-slide",
                        Animation::new(Duration::from_millis(450)).with_easing(gpui::ease_out_quint()),
                        |el, delta| el.opacity(delta),
                    )
                    .child(body)
                    .child(
                        div()
                            .id("news-close")
                            .absolute()
                            .top(px(10.))
                            .right(px(24.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .on_click(move |_, _, cx| {
                                this_close.update(cx, |app, cx| {
                                    app.news_open = false;
                                    cx.notify();
                                });
                            })
                            .child(
                                div()
                                    .size(px(28.))
                                    .rounded(px(50.))
                                    .border_1()
                                    .border_color(gpui::white())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(14.))
                                    .child("X"),
                            )
                            .child(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(lang::ejs("landing.newsExitButton", &[])),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for LauncherApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let this_keys = this.clone();
        let mut root = div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(0x171614))
            .text_color(gpui::white())
            .font_family(FONT_BOOK)
            .text_size(px(12.))
            .overflow_hidden()
            .on_key_down(move |ev, window, cx| {
                let key = ev.keystroke.key.clone();
                this_keys.update(cx, |app, cx| app.handle_key(&key, window, cx));
            })
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                let _ = window;
            });

        if self.main_visible {
            root = root.child(
                div()
                    .id("bg-layer")
                    .absolute()
                    .top(px(22.))
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .overflow_hidden()
                    .child(
                        img(format!("assets/images/backgrounds/{}.jpg", self.bkid))
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    ),
            );
        }

        root = root.child(self.render_frame_bar(window, cx));

        // Views are only rendered once the distribution index finished loading —
        // until then only the loading overlay is shown (like #main display:none).
        let view_el: AnyElement = if self.main_visible {
            self.render_view(window, cx)
        } else {
            div().into_any_element()
        };
        let mut content = div()
            .relative()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .child(view_el);
        if self.main_visible {
            content = content.child(
                div()
                    .id("main-gradient")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(linear_gradient(
                        0.0,
                        linear_color_stop(rgba(0x000000bf), 0.0),
                        linear_color_stop(rgba(0x00000000), 1.0),
                    )),
            );
        }
        root = root.child(content);

        if self.loading_visible {
            root = root.child(
                div()
                    .absolute()
                    .top(px(22.))
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .child(self.render_loading()),
            );
        }

        if let Some(overlay) = self.render_overlay(window, cx) {
            root = root.child(
                div()
                    .absolute()
                    .top(px(22.))
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .child(overlay),
            );
        }

        root
    }
}
