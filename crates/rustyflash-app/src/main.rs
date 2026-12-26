#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
const SELECT_IMAGE_LABEL: &str = "Select OS image (Cmd+O)";
#[cfg(not(target_os = "macos"))]
const SELECT_IMAGE_LABEL: &str = "Select OS image (Ctrl+O)";

#[cfg(target_os = "macos")]
const CHANGE_IMAGE_LABEL: &str = "Click to change image (Cmd+O)";
#[cfg(not(target_os = "macos"))]
const CHANGE_IMAGE_LABEL: &str = "Click to change image (Ctrl+O)";

mod model;
mod theme;

use gpui::{
    App, Application, Bounds, ClipboardItem, Context, IntoElement, KeyDownEvent, MouseButton,
    Render, SharedString, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, rgba,
    size,
};
use model::{
    AppStatus, AppViewModel, ThemeMode, format_bytes, is_full_disk_access_error,
    open_macos_privacy_settings,
};
use std::path::PathBuf;
use std::time::Duration;
use theme::{ThemeConfig, ThemeTokens};

struct RustyFlashView {
    vm: AppViewModel,
    themes: ThemeConfig,
    xml_copied: bool,
    was_active: bool,
}

impl RustyFlashView {
    fn new(cx: &mut Context<Self>) -> Self {
        // 30Hz UI refresh ticker while flashing/verifying, plus 1 final repaint on completion/error.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                let keep_going = this
                    .update(cx, |view, cx| {
                        let is_active = view.vm.telemetry.lock().unwrap().active;
                        if is_active || view.was_active {
                            view.was_active = is_active;
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
        })
        .detach();

        Self {
            vm: AppViewModel::new(),
            themes: ThemeConfig::load_or_default(),
            xml_copied: false,
            was_active: false,
        }
    }

    fn copy_unattend_xml(&mut self, xml: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(xml));
        self.xml_copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |view, cx| {
                view.xml_copied = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn active_unattend_summary(&self) -> String {
        let cfg = &self.vm.power.unattend;
        let mut flags = Vec::new();
        if cfg.bypass_requirements {
            flags.push("TPM/RAM/SecureBoot bypass".to_string());
        }
        if cfg.bypass_microsoft_account {
            flags.push("BYPASSNRO".to_string());
        }
        if let Some(ref user) = cfg.local_username
            && !user.is_empty()
        {
            flags.push(format!("Local user: {user}"));
        }
        if cfg.disable_telemetry_privacy {
            flags.push("Privacy defaults".to_string());
        }
        if flags.is_empty() {
            "Standard Windows 11 OOBE (no bypass flags active)".into()
        } else {
            flags.join(" • ")
        }
    }

    fn open_image_picker(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select OS Image".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |view, cx| {
                    if let Err(err) = view.vm.select_image(&path) {
                        view.vm.status_message = format!("Load error: {err}");
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn load_sample_fixture(&mut self) {
        let candidates = [
            PathBuf::from("tests/fixtures/generated/golden_boot.img.zst"),
            PathBuf::from("tests/fixtures/generated/golden_boot.img"),
            PathBuf::from("demo_workspace/golden_boot.img.zst"),
        ];
        for path in candidates {
            if path.exists() {
                if let Err(err) = self.vm.select_image(&path) {
                    self.vm.status_message = format!("Load error: {err}");
                }
                return;
            }
        }
        self.vm.status_message =
            "No sample image found — click Select OS image to choose a local .iso or .img.".into();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let cmd = event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
        if cmd && key == "o" {
            self.open_image_picker(cx);
            cx.notify();
        } else if cmd && key == "r" {
            self.vm.refresh_host_drives();
            cx.notify();
        } else if cmd && key == "enter" {
            if let Err(err) = self.vm.request_flash() {
                self.vm.status_message = err;
            }
            cx.notify();
        } else if key == "escape" {
            if self.vm.power.show_unattend_modal {
                self.vm.power.show_unattend_modal = false;
            } else if self.vm.show_safety_sheet {
                self.vm.show_safety_sheet = false;
            } else if self.vm.telemetry.lock().unwrap().active {
                self.vm.cancel_flash();
            }
            cx.notify();
        }
    }
}

/// Crisp vector-geometry top-bar emblem for "The Ignited Drive" with central pulse kink.
fn ignited_drive_mark(p: ThemeTokens, led_color: u32) -> impl IntoElement {
    div()
        .w(px(26.0))
        .h(px(26.0))
        .rounded(px(6.0))
        .bg(rgb(0x16161C))
        .border_1()
        .border_color(rgb(p.border_hairline))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(
            // Brushed dark metallic USB connector plug with two recessed port cutouts
            div()
                .w(px(9.0))
                .h(px(5.0))
                .rounded_t(px(1.5))
                .bg(rgb(0x454552))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .child(div().w(px(2.0)).h(px(2.0)).bg(rgb(0x09090B)))
                .child(div().w(px(2.0)).h(px(2.0)).bg(rgb(0x09090B))),
        )
        .child(
            // Chamfered matte anodized drive chassis with oscilloscope pulse kink LED
            div()
                .w(px(13.0))
                .h(px(15.0))
                .rounded(px(2.5))
                .bg(rgb(0x23232B))
                .border_1()
                .border_color(rgb(0x32323D))
                .flex()
                .flex_col()
                .items_center()
                .justify_between()
                .py(px(1.5))
                .child(
                    // Pulse-kinked vertical LED trace (top stem -> sharp zig-zag kink -> bottom stem)
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .w(px(2.0))
                                .h(px(3.0))
                                .rounded_t(px(1.0))
                                .bg(rgb(led_color)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .w(px(3.5))
                                        .h(px(1.5))
                                        .rounded(px(1.0))
                                        .bg(rgb(0xFFB067)),
                                )
                                .child(
                                    div()
                                        .w(px(2.5))
                                        .h(px(1.5))
                                        .rounded(px(1.0))
                                        .bg(rgb(led_color)),
                                ),
                        )
                        .child(
                            div()
                                .w(px(2.0))
                                .h(px(3.0))
                                .rounded_b(px(1.0))
                                .bg(rgb(led_color)),
                        ),
                )
                .child(
                    // Subtle lanyard slot
                    div()
                        .w(px(5.0))
                        .h(px(1.5))
                        .rounded(px(1.0))
                        .bg(rgb(0x09090B)),
                ),
        )
}

/// Helper to create a precision hardware card with a subtle 1px top rim-light highlight.
fn hardware_card(p: ThemeTokens) -> gpui::Div {
    div()
        .rounded(px(8.0))
        .bg(rgb(p.surface_card))
        .border_1()
        .border_color(rgb(p.border_hairline))
        .overflow_hidden()
}

fn meta_row(label: &str, value: String, p: ThemeTokens) -> impl IntoElement {
    div()
        .flex()
        .justify_between()
        .items_center()
        .text_xs()
        .child(
            div()
                .text_color(rgb(p.text_secondary))
                .child(SharedString::from(label.to_string())),
        )
        .child(
            div()
                .text_color(rgb(p.text_primary))
                .child(SharedString::from(value)),
        )
}

impl Render for RustyFlashView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.themes.for_mode(self.vm.theme);
        let tel = self.vm.telemetry.lock().unwrap().clone();
        let status = tel.status;

        // Warm Rust-copper during flashing; shifts cleanly to signal green during SHA-256 verification.
        let active_signal = match status {
            AppStatus::Verifying | AppStatus::Complete => p.verified,
            AppStatus::Error => p.danger,
            AppStatus::Ready | AppStatus::Flashing => p.accent,
        };
        let status_color = match status {
            AppStatus::Ready => p.text_secondary,
            AppStatus::Flashing => p.accent,
            AppStatus::Verifying | AppStatus::Complete => p.verified,
            AppStatus::Error => p.danger,
        };

        let eligible_count = self.vm.eligible_drives().len();
        let blocked_count = self.vm.blocked_drives().len();
        let selected_count = self.vm.selected_eligible_drives().len();
        let can_flash = self.vm.source_image.is_some() && selected_count > 0;

        // Top Bar
        let top_bar = div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_2()
            .bg(rgb(p.surface_card))
            .border_b_1()
            .border_color(rgb(p.border_hairline))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(ignited_drive_mark(p, active_signal))
                    .child(
                        div()
                            .text_base()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(p.text_primary))
                            .child("RUSTYFLASH"),
                    )
                    .child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(rgb(p.surface_elevated))
                            .border_1()
                            .border_color(rgb(status_color))
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(status_color))
                            .child(status.label()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .bg(rgb(p.surface_elevated))
                            .border_1()
                            .border_color(rgb(p.border_hairline))
                            .text_xs()
                            .text_color(rgb(p.text_secondary))
                            .child(div().w(px(7.0)).h(px(7.0)).rounded(px(4.0)).bg(rgb(
                                if self.vm.mcp_connected {
                                    p.verified
                                } else {
                                    p.text_secondary
                                },
                            )))
                            .child("MCP"),
                    )
                    .child(
                        div()
                            .id("virtual-mode-btn")
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .bg(if self.vm.virtual_disk_mode {
                                rgba(p.accent_tint)
                            } else {
                                rgb(p.surface_elevated)
                            })
                            .border_1()
                            .border_color(rgb(if self.vm.virtual_disk_mode {
                                p.accent
                            } else {
                                p.border_hairline
                            }))
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(if self.vm.virtual_disk_mode {
                                p.accent
                            } else {
                                p.text_primary
                            }))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.vm.toggle_virtual_mode();
                                cx.notify();
                            }))
                            .child(if self.vm.virtual_disk_mode {
                                "VIRTUAL MODE: ON"
                            } else {
                                "VIRTUAL MODE: OFF"
                            }),
                    )
                    .child(
                        div()
                            .id("theme-toggle-btn")
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .bg(rgb(p.surface_elevated))
                            .border_1()
                            .border_color(rgb(p.border_hairline))
                            .text_xs()
                            .text_color(rgb(p.text_primary))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.vm.toggle_theme();
                                cx.notify();
                            }))
                            .child(match self.vm.theme {
                                ThemeMode::Dark => div()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(rgb(p.accent)),
                                ThemeMode::Light => div()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .rounded(px(4.0))
                                    .bg(rgb(p.text_primary)),
                            })
                            .child(match self.vm.theme {
                                ThemeMode::Dark => "Light",
                                ThemeMode::Light => "Dark",
                            }),
                    ),
            );

        // Card 1: Source Image (taller dashed dropzone + structured metadata footer)
        let source_card = hardware_card(p)
            .flex_1()
            .flex()
            .flex_col()
            .child(div().h(px(1.0)).w_full().bg(rgba(p.card_top_highlight)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_3()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(p.text_secondary))
                                    .child("01 // SOURCE IMAGE"),
                            )
                            .child(
                                div()
                                    .id("load-sample-btn")
                                    .px_2()
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(rgb(p.surface_elevated))
                                    .border_1()
                                    .border_color(rgb(p.border_hairline))
                                    .text_xs()
                                    .text_color(rgb(p.text_secondary))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.load_sample_fixture();
                                        cx.notify();
                                    }))
                                    .child("Sample"),
                            ),
                    )
                    .child(
                        div()
                            .id("load-source-btn")
                            .flex_1()
                            .p_4()
                            .rounded(px(6.0))
                            .bg(rgb(p.surface_elevated))
                            .border_1()
                            .when(self.vm.source_image.is_none(), |el| el.border_dashed())
                            .border_color(rgb(if self.vm.source_image.is_some() {
                                p.accent
                            } else {
                                p.border_hairline
                            }))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_image_picker(cx);
                                cx.notify();
                            }))
                            .child(if let Some(ref src) = self.vm.source_image {
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(p.text_primary))
                                            .child(SharedString::from(src.file_name.clone())),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap_1()
                                            .child(badge(
                                                src.compression.label(),
                                                p.accent,
                                                0x0C0C0E,
                                            ))
                                            .child(badge(
                                                if src.bootable { "BOOTABLE" } else { "RAW" },
                                                p.verified,
                                                0x0C0C0E,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(p.text_secondary))
                                            .child(CHANGE_IMAGE_LABEL),
                                    )
                            } else {
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(32.0))
                                            .h(px(32.0))
                                            .rounded(px(8.0))
                                            .bg(rgb(p.surface_card))
                                            .border_1()
                                            .border_color(rgb(p.border_hairline))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(rgb(p.text_secondary))
                                            .child("+"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(rgb(p.text_primary))
                                            .child(SELECT_IMAGE_LABEL),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(p.text_secondary))
                                            .child(".iso .img .raw .gz .xz .zst .bz2 .zip"),
                                    )
                            }),
                    )
                    // Clean metadata rows at the bottom of Card 01
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .pt_2()
                            .border_t_1()
                            .border_color(rgb(p.border_hairline))
                            .child(meta_row(
                                "Size",
                                self.vm
                                    .source_image
                                    .as_ref()
                                    .map(|s| format_bytes(s.compressed_size))
                                    .unwrap_or_else(|| "—".into()),
                                p,
                            ))
                            .child(meta_row(
                                "Partition",
                                self.vm
                                    .source_image
                                    .as_ref()
                                    .map(|s| format!("{:?}", s.partition_table))
                                    .unwrap_or_else(|| "—".into()),
                                p,
                            ))
                            .child(meta_row(
                                "SHA-256",
                                self.vm
                                    .source_sha256
                                    .as_ref()
                                    .map(|h| format!("{}...", &h[..14]))
                                    .unwrap_or_else(|| "pending".into()),
                                p,
                            )),
                    ),
            );

        // Card 2: Target Drives (intentional empty-state hint when 0 eligible targets)
        let target_area = if eligible_count == 0 {
            div()
                .flex_1()
                .p_4()
                .rounded(px(6.0))
                .bg(rgb(p.surface_elevated))
                .border_1()
                .border_dashed()
                .border_color(rgb(p.border_hairline))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(p.text_secondary))
                        .text_center()
                        .child("Insert a removable USB/SD drive or click + Virtual Disk"),
                )
        } else {
            let mut target_list = div().flex_1().flex().flex_col().gap_2();
            for row in self.vm.eligible_drives() {
                let id = row.evaluated.drive.id.clone();
                let id_click = id.clone();
                let is_selected = row.selected;
                let fail_reason = tel.failed_drives.get(&id).cloned();
                let is_failed = fail_reason.is_some();
                target_list = target_list.child(
                    div()
                        .id(SharedString::from(format!("drive-{id}")))
                        .p_2()
                        .rounded(px(6.0))
                        .bg(if is_selected {
                            rgba(p.accent_tint)
                        } else {
                            rgb(p.surface_elevated)
                        })
                        .border_1()
                        .border_color(rgb(if is_failed {
                            p.danger
                        } else if is_selected {
                            p.accent
                        } else {
                            p.border_hairline
                        }))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.vm.toggle_drive_selection(&id_click);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .items_center()
                                .gap_1()
                                .text_xs()
                                .text_color(rgb(p.text_primary))
                                .child(SharedString::from(row.evaluated.drive.display_name.clone()))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .when(is_failed, |el| {
                                            el.child(badge("FAILED", p.danger, 0xFFFFFF))
                                        })
                                        .child(SharedString::from(format_bytes(
                                            row.evaluated.drive.size_bytes,
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(if is_failed {
                                    p.danger
                                } else if is_selected {
                                    p.accent
                                } else {
                                    p.text_secondary
                                }))
                                .child(SharedString::from(if is_selected {
                                    format!("[SELECTED] {}", row.evaluated.drive.id)
                                } else {
                                    row.evaluated.drive.id.clone()
                                })),
                        )
                        .when_some(fail_reason, |el, reason| {
                            let short = if reason.len() > 64 {
                                format!("{}...", &reason[..61])
                            } else {
                                reason
                            };
                            el.child(
                                div()
                                    .pt(px(2.0))
                                    .text_xs()
                                    .text_color(rgb(p.danger))
                                    .child(SharedString::from(short)),
                            )
                        }),
                );
            }
            target_list
        };

        let target_card = hardware_card(p)
            .flex_1()
            .flex()
            .flex_col()
            .child(div().h(px(1.0)).w_full().bg(rgba(p.card_top_highlight)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(p.text_secondary))
                                    .child(SharedString::from(format!(
                                        "02 // TARGETS ({selected_count}/{eligible_count})"
                                    ))),
                            )
                            .child(
                                div()
                                    .id("add-virtual-disk-btn")
                                    .px_2()
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(rgb(p.surface_elevated))
                                    .border_1()
                                    .border_color(rgb(p.border_hairline))
                                    .text_xs()
                                    .text_color(rgb(p.accent))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let _ = this.vm.add_virtual_disk(16);
                                        cx.notify();
                                    }))
                                    .child("+ Virtual Disk"),
                            ),
                    )
                    .when(self.vm.virtual_disk_mode, |el| {
                        el.child(
                            div()
                                .px_2()
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(rgb(p.surface_elevated))
                                .border_1()
                                .border_color(rgb(p.border_hairline))
                                .text_xs()
                                .text_color(rgb(p.text_secondary))
                                .child("Virtual Mode active — physical USB drives are hidden."),
                        )
                    })
                    .child(target_area)
                    .child(
                        div()
                            .pt_2()
                            .border_t_1()
                            .border_color(rgb(p.border_hairline))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .id("locked-drives-toggle")
                                    .text_xs()
                                    .text_color(rgb(p.text_secondary))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.vm.show_locked_drives = !this.vm.show_locked_drives;
                                        cx.notify();
                                    }))
                                    .child(SharedString::from(if self.vm.show_locked_drives {
                                        format!("Locked System Drives: {blocked_count} [-]")
                                    } else {
                                        format!("Locked System Drives: {blocked_count} [+]")
                                    })),
                            )
                            .when(self.vm.show_locked_drives, |el| {
                                let mut locked = div().flex().flex_col().gap_1();
                                for row in self.vm.blocked_drives() {
                                    locked = locked.child(
                                        div()
                                            .px_2()
                                            .py(px(3.0))
                                            .rounded(px(4.0))
                                            .bg(rgb(p.window_bg))
                                            .border_1()
                                            .border_color(rgb(p.border_hairline))
                                            .text_xs()
                                            .text_color(rgb(p.text_secondary))
                                            .child(SharedString::from(format!(
                                                "[LOCKED] {} ({})",
                                                row.evaluated.drive.id,
                                                format_bytes(row.evaluated.drive.size_bytes)
                                            ))),
                                    );
                                }
                                el.child(locked)
                            }),
                    ),
            );

        // Card 3: Flash & Telemetry (muted sparkline while idle -> copper flashing -> green verify)
        let peak = tel.peak_mbps.max(1.0);
        let spark_idle = !tel.active && tel.peak_mbps == 0.0;
        let spark_color = if spark_idle {
            p.border_hairline
        } else {
            match status {
                AppStatus::Verifying | AppStatus::Complete => p.verified,
                _ => p.accent,
            }
        };
        let mut sparkline_bars = div()
            .flex()
            .items_end()
            .gap(px(2.0))
            .h(px(64.0))
            .p_1()
            .rounded(px(4.0))
            .bg(rgb(p.surface_elevated))
            .border_1()
            .border_color(rgb(p.border_hairline));
        for sample in &tel.sparkline {
            let frac = if spark_idle {
                0.08
            } else {
                (*sample / peak).clamp(0.06, 1.0) as f32
            };
            sparkline_bars = sparkline_bars.child(
                div()
                    .flex_1()
                    .h(px(54.0 * frac))
                    .rounded(px(1.0))
                    .bg(rgb(spark_color)),
            );
        }

        let flash_pct = (tel.flash_progress * 100.0).round() as u32;
        let verify_pct = (tel.verify_progress * 100.0).round() as u32;

        // Primary CTA button: muted disabled state when !can_flash && !tel.active
        let flash_btn = if tel.active {
            div()
                .id("flash-action-btn")
                .flex_1()
                .py_2()
                .rounded(px(6.0))
                .bg(rgb(p.danger))
                .text_center()
                .text_xs()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(0xFFFFFF))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.vm.cancel_flash();
                    cx.notify();
                }))
                .child("CANCEL")
        } else if can_flash {
            div()
                .id("flash-action-btn")
                .flex_1()
                .py_2()
                .rounded(px(6.0))
                .bg(rgb(p.accent))
                .hover(|s| s.bg(rgb(p.accent_hover)))
                .text_center()
                .text_xs()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(0x0C0C0E))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Err(err) = this.vm.request_flash() {
                        this.vm.status_message = err;
                    }
                    cx.notify();
                }))
                .child("FLASH")
        } else {
            div()
                .id("flash-action-btn")
                .flex_1()
                .py_2()
                .rounded(px(6.0))
                .bg(rgb(p.surface_elevated))
                .border_1()
                .border_color(rgb(p.border_hairline))
                .text_center()
                .text_xs()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(p.text_secondary))
                .cursor_default()
                .child("FLASH")
        };

        let telemetry_card = hardware_card(p)
            .flex_1()
            .flex()
            .flex_col()
            .child(div().h(px(1.0)).w_full().bg(rgba(p.card_top_highlight)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap_3()
                    .p_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(p.text_secondary))
                                    .child("03 // FLASH & TELEMETRY"),
                            )
                            .child(sparkline_bars)
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .text_xs()
                                    .text_color(rgb(p.text_primary))
                                    .child(SharedString::from(format!(
                                        "{:.1} MB/s",
                                        tel.current_mbps
                                    )))
                                    .child(SharedString::from(format!(
                                        "Peak {:.1} MB/s",
                                        tel.peak_mbps
                                    ))),
                            )
                            // Segmented Flash (Copper / Danger Red on error) -> Verify (Signal Green) progress bar
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .h(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .rounded(px(3.0))
                                            .bg(rgb(p.surface_elevated))
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(gpui::relative(tel.flash_progress))
                                                    .rounded(px(3.0))
                                                    .bg(rgb(if status == AppStatus::Error {
                                                        p.danger
                                                    } else {
                                                        p.accent
                                                    })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .rounded(px(3.0))
                                            .bg(rgb(p.surface_elevated))
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(gpui::relative(tel.verify_progress))
                                                    .rounded(px(3.0))
                                                    .bg(rgb(p.verified)),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(if status == AppStatus::Error {
                                        p.danger
                                    } else {
                                        p.text_secondary
                                    }))
                                    .child(SharedString::from(format!(
                                        "Write {flash_pct}% -> Verify {verify_pct}%"
                                    ))),
                            )
                            .when_some(tel.last_error.clone(), |el, err_msg| {
                                let needs_fda = is_full_disk_access_error(&err_msg);
                                let short = if err_msg.len() > 110 {
                                    format!("{}...", &err_msg[..107])
                                } else {
                                    err_msg
                                };
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .px_2()
                                        .py(px(6.0))
                                        .rounded(px(5.0))
                                        .bg(rgba(0xEF44_4422))
                                        .border_1()
                                        .border_color(rgb(p.danger))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(p.danger))
                                                .child(SharedString::from(short)),
                                        )
                                        .when(needs_fda, |banner| {
                                            banner.child(
                                                div()
                                                    .id("open-privacy-settings-btn")
                                                    .px_2()
                                                    .py(px(4.0))
                                                    .rounded(px(4.0))
                                                    .bg(rgb(p.surface_elevated))
                                                    .border_1()
                                                    .border_color(rgb(p.danger))
                                                    .text_center()
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(rgb(p.text_primary))
                                                    .cursor_pointer()
                                                    .on_click(|_, _, _| {
                                                        open_macos_privacy_settings();
                                                    })
                                                    .child("Open Privacy Settings"),
                                            )
                                        }),
                                )
                            })
                            .child(
                                div().flex().gap_2().child(flash_btn).child(
                                    div()
                                        .id("eject-all-btn")
                                        .px_3()
                                        .py_2()
                                        .rounded(px(6.0))
                                        .bg(rgb(p.surface_elevated))
                                        .border_1()
                                        .border_color(rgb(p.border_hairline))
                                        .text_xs()
                                        .text_color(rgb(p.text_primary))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.vm.eject_all();
                                            cx.notify();
                                        }))
                                        .child("Eject All"),
                                ),
                            ),
                    )
                    // Compact summary strip underneath the buttons
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .pt_2()
                            .border_t_1()
                            .border_color(rgb(p.border_hairline))
                            .child(meta_row(
                                "Mode",
                                if self.vm.virtual_disk_mode {
                                    "Virtual Disk".into()
                                } else {
                                    "Physical USB".into()
                                },
                                p,
                            ))
                            .child(meta_row(
                                "Verify",
                                if self.vm.power.verify_after_write {
                                    "Cold SHA-256".into()
                                } else {
                                    "Disabled".into()
                                },
                                p,
                            ))
                            .child(meta_row(
                                "Auto-Eject",
                                if self.vm.power.auto_eject {
                                    "Enabled".into()
                                } else {
                                    "Disabled".into()
                                },
                                p,
                            )),
                    ),
            );

        // Collapsible Power Drawer
        let power_drawer = hardware_card(p)
            .flex()
            .flex_col()
            .child(div().h(px(1.0)).w_full().bg(rgba(p.card_top_highlight)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .child(
                        div()
                            .id("power-drawer-toggle")
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.vm.power.expanded = !this.vm.power.expanded;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(p.text_secondary))
                                    .child(if self.vm.power.expanded {
                                        "POWER OPTIONS // VERIFY, WIN11 UNATTEND, LINUX PERSISTENCE [-]"
                                    } else {
                                        "POWER OPTIONS // VERIFY, WIN11 UNATTEND, LINUX PERSISTENCE [+]"
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .justify_end()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .max_w_full()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_xs()
                                            .text_color(rgb(match status {
                                                AppStatus::Error => p.danger,
                                                AppStatus::Complete => p.verified,
                                                _ => p.text_secondary,
                                            }))
                                            .child(SharedString::from(
                                                tel.status_detail.clone().unwrap_or_else(|| {
                                                    self.vm.status_message.clone()
                                                }),
                                            )),
                                    ),
                            ),
                    )
                    .when(self.vm.power.expanded, |el| {
                        el.child(
                            div()
                                .flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .id("toggle-verify")
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.0))
                                        .bg(rgb(p.surface_elevated))
                                        .border_1()
                                        .border_color(rgb(p.border_hairline))
                                        .text_xs()
                                        .text_color(rgb(if self.vm.power.verify_after_write {
                                            p.verified
                                        } else {
                                            p.text_secondary
                                        }))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.vm.power.verify_after_write =
                                                !this.vm.power.verify_after_write;
                                            cx.notify();
                                        }))
                                        .child(if self.vm.power.verify_after_write {
                                            "[x] Cold SHA-256 Verify"
                                        } else {
                                            "[ ] Cold SHA-256 Verify"
                                        }),
                                )
                                .child(
                                    div()
                                        .id("toggle-auto-eject")
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.0))
                                        .bg(rgb(p.surface_elevated))
                                        .border_1()
                                        .border_color(rgb(p.border_hairline))
                                        .text_xs()
                                        .text_color(rgb(if self.vm.power.auto_eject {
                                            p.verified
                                        } else {
                                            p.text_secondary
                                        }))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.vm.power.auto_eject = !this.vm.power.auto_eject;
                                            cx.notify();
                                        }))
                                        .child(if self.vm.power.auto_eject {
                                            "[x] Auto-Eject"
                                        } else {
                                            "[ ] Auto-Eject"
                                        }),
                                )
                                .child(
                                    div()
                                        .id("toggle-unattend")
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.0))
                                        .bg(rgb(p.surface_elevated))
                                        .border_1()
                                        .border_color(rgb(p.border_hairline))
                                        .text_xs()
                                        .text_color(rgb(if self.vm.power.enable_unattend {
                                            p.accent
                                        } else {
                                            p.text_secondary
                                        }))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.vm.power.enable_unattend =
                                                !this.vm.power.enable_unattend;
                                            cx.notify();
                                        }))
                                        .child(if self.vm.power.enable_unattend {
                                            "[x] Win11 Unattend (TPM/MSA)"
                                        } else {
                                            "[ ] Win11 Unattend (TPM/MSA)"
                                        }),
                                )
                                .child(
                                    div()
                                        .id("preview-xml-btn")
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.0))
                                        .bg(rgb(p.surface_elevated))
                                        .border_1()
                                        .border_color(rgb(p.border_hairline))
                                        .text_xs()
                                        .text_color(rgb(p.text_primary))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.vm.power.show_unattend_modal = true;
                                            cx.notify();
                                        }))
                                        .child("Preview XML"),
                                )
                                .child(
                                    div()
                                        .id("persistence-step-btn")
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.0))
                                        .bg(rgb(p.surface_elevated))
                                        .border_1()
                                        .border_color(rgb(p.border_hairline))
                                        .text_xs()
                                        .text_color(rgb(p.text_primary))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.vm.power.linux_persistence_mib =
                                                (this.vm.power.linux_persistence_mib + 1024) % 5120;
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(format!(
                                            "Linux Persistence: {} MiB",
                                            self.vm.power.linux_persistence_mib
                                        ))),
                                ),
                        )
                    }),
            );

        // Root 920x600 zero-scroll hardware instrument frame
        div()
            .id("root")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.window_bg))
            .text_color(rgb(p.text_primary))
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(top_bar)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .gap_3()
                            .child(source_card)
                            .child(target_card)
                            .child(telemetry_card),
                    )
                    .child(power_drawer),
            )
            // High-friction Safety Confirmation Sheet before physical writes (bounded + scrollable)
            .when(self.vm.show_safety_sheet, |el| {
                let selected_targets: Vec<String> = self
                    .vm
                    .selected_eligible_drives()
                    .iter()
                    .map(|r| {
                        format!(
                            "{} — {} ({})",
                            r.evaluated.drive.id,
                            r.evaluated.drive.display_name,
                            format_bytes(r.evaluated.drive.size_bytes)
                        )
                    })
                    .collect();
                let mut target_rows = div().flex().flex_col().gap_1();
                for line in selected_targets {
                    target_rows = target_rows.child(
                        div()
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .bg(rgb(p.window_bg))
                            .border_1()
                            .border_color(rgb(p.border_hairline))
                            .text_xs()
                            .text_color(rgb(p.text_primary))
                            .child(SharedString::from(line)),
                    );
                }
                el.child(
                    div()
                        .id("safety-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x0000_00BB))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.vm.show_safety_sheet = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .id("safety-modal-card")
                                .w(px(460.0))
                                .max_w_full()
                                .max_h(px(460.0))
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .rounded(px(8.0))
                                .bg(rgb(p.surface_card))
                                .border_1()
                                .border_color(rgb(p.danger))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(|_, _, cx| {
                                    cx.stop_propagation();
                                })
                                // Fixed Header
                                .child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px_4()
                                        .py_3()
                                        .border_b_1()
                                        .border_color(rgb(p.border_hairline))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(rgb(p.danger))
                                                .child("CONFIRM PHYSICAL DRIVE ERASE"),
                                        ),
                                )
                                // Scrollable Body
                                .child(
                                    div()
                                        .id("safety-sheet-scroll")
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .px_4()
                                        .py_3()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(p.text_primary))
                                                .child("All existing partitions and data on the selected physical USB drive(s) will be permanently overwritten:"),
                                        )
                                        .child(target_rows)
                                        .when(self.vm.needs_macos_elevation(), |el| {
                                            el.child(
                                                div()
                                                    .p_2()
                                                    .rounded(px(4.0))
                                                    .bg(rgba(p.accent_tint))
                                                    .border_1()
                                                    .border_color(rgb(p.accent))
                                                    .text_xs()
                                                    .text_color(rgb(p.text_primary))
                                                    .child("Touch ID / Administrator Authorization: macOS will prompt once to authorize direct access to raw /dev/rdiskN devices for both writing and verification."),
                                            )
                                        }),
                                )
                                // Fixed Footer
                                .child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .justify_end()
                                        .gap_2()
                                        .px_4()
                                        .py_3()
                                        .border_t_1()
                                        .border_color(rgb(p.border_hairline))
                                        .child(
                                            div()
                                                .id("cancel-safety-btn")
                                                .px_3()
                                                .py_1()
                                                .rounded(px(4.0))
                                                .bg(rgb(p.surface_elevated))
                                                .border_1()
                                                .border_color(rgb(p.border_hairline))
                                                .text_xs()
                                                .text_color(rgb(p.text_primary))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.vm.show_safety_sheet = false;
                                                    cx.notify();
                                                }))
                                                .child("Cancel (Esc)"),
                                        )
                                        .child(
                                            div()
                                                .id("confirm-safety-btn")
                                                .px_3()
                                                .py_1()
                                                .rounded(px(4.0))
                                                .bg(rgb(p.danger))
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(rgb(0xFFFFFF))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if let Err(err) = this.vm.confirm_and_flash() {
                                                        this.vm.status_message = err;
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(if self.vm.needs_macos_elevation() {
                                                    "Authenticate & Flash"
                                                } else {
                                                    "Erase & Flash"
                                                }),
                                        ),
                                ),
                        ),
                )
            })
            // Windows 11 autounattend.xml Preview Modal (bounded 680x460, 3 pinned sections, scrollable)
            .when(self.vm.power.show_unattend_modal, |el| {
                let xml = self.vm.unattend_preview_xml();
                let xml_for_copy = xml.clone();
                let summary = self.active_unattend_summary();
                let copied = self.xml_copied;
                let mut xml_lines = div().flex().flex_col();
                for line in xml.lines() {
                    xml_lines = xml_lines.child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(11.5))
                            .line_height(gpui::relative(1.5))
                            .font_family("Menlo")
                            .text_color(rgb(p.text_primary))
                            .child(SharedString::from(line.to_string())),
                    );
                }
                el.child(
                    div()
                        .id("xml-modal-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x0000_00BB))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.vm.power.show_unattend_modal = false;
                            this.xml_copied = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .id("xml-modal-card")
                                .w(px(680.0))
                                .max_w_full()
                                .h(px(460.0))
                                .max_h(px(500.0))
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .rounded(px(8.0))
                                .bg(rgb(p.surface_card))
                                .border_1()
                                .border_color(rgb(p.border_hairline))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(|_, _, cx| {
                                    cx.stop_propagation();
                                })
                                // Fixed Header
                                .child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px_4()
                                        .py_3()
                                        .border_b_1()
                                        .border_color(rgb(p.border_hairline))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(rgb(p.text_primary))
                                                .child("autounattend.xml Preview"),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .id("copy-xml-btn")
                                                        .px_2()
                                                        .py_1()
                                                        .rounded(px(4.0))
                                                        .bg(rgb(p.surface_elevated))
                                                        .border_1()
                                                        .border_color(rgb(if copied {
                                                            p.verified
                                                        } else {
                                                            p.border_hairline
                                                        }))
                                                        .text_xs()
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(rgb(if copied {
                                                            p.verified
                                                        } else {
                                                            p.text_primary
                                                        }))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.copy_unattend_xml(
                                                                xml_for_copy.clone(),
                                                                cx,
                                                            );
                                                        }))
                                                        .child(if copied {
                                                            "Copied!"
                                                        } else {
                                                            "Copy XML"
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .id("close-xml-modal")
                                                        .px_2()
                                                        .py_1()
                                                        .rounded(px(4.0))
                                                        .bg(rgb(p.surface_elevated))
                                                        .border_1()
                                                        .border_color(rgb(p.border_hairline))
                                                        .text_xs()
                                                        .text_color(rgb(p.text_secondary))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.vm.power.show_unattend_modal = false;
                                                            this.xml_copied = false;
                                                            cx.notify();
                                                        }))
                                                        .child("Close (Esc)"),
                                                ),
                                        ),
                                )
                                // Scrollable Code Body (vertical + horizontal scroll, no mid-tag wrap)
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .p_3()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .id("xml-preview-scroll")
                                                .flex_1()
                                                .min_h_0()
                                                .overflow_scroll()
                                                .p_3()
                                                .rounded(px(6.0))
                                                .bg(rgb(p.window_bg))
                                                .border_1()
                                                .border_color(rgb(p.border_hairline))
                                                .child(xml_lines),
                                        ),
                                )
                                // Fixed Footer
                                .child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .px_4()
                                        .py_3()
                                        .border_t_1()
                                        .border_color(rgb(p.border_hairline))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(p.text_secondary))
                                                .child(SharedString::from(summary)),
                                        )
                                        .child(
                                            div()
                                                .id("done-xml-modal")
                                                .px_3()
                                                .py_1()
                                                .rounded(px(4.0))
                                                .bg(rgb(p.accent))
                                                .hover(|s| s.bg(rgb(p.accent_hover)))
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(rgb(0x0C0C0E))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.vm.power.show_unattend_modal = false;
                                                    this.xml_copied = false;
                                                    cx.notify();
                                                }))
                                                .child("Done"),
                                        ),
                                ),
                        ),
                )
            })
    }
}

fn badge(text: &str, bg_hex: u32, fg_hex: u32) -> impl IntoElement {
    div()
        .px_2()
        .py(px(1.0))
        .rounded(px(3.0))
        .bg(rgb(bg_hex))
        .text_xs()
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(fg_hex))
        .child(SharedString::from(text.to_string()))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--benchmark-startup-exit") {
        let vm = AppViewModel::new();
        std::hint::black_box(vm.drives.len());
        return;
    }

    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(920.0), px(600.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(RustyFlashView::new),
        )
        .expect("failed to open RustyFlash window");
        cx.activate(true);
    });
}
