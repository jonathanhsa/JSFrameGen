use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Sense,
    Stroke, Vec2,
};

use crate::state::{FlowQuality, HudPosition, JsFrameGenState, Multiplier, SidebarTab};

// NVIDIA-inspired dark obsidian glass palette
const ACCENT: Color32 = Color32::from_rgb(118, 185, 0); // #76B900
const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(118, 185, 0, 38);
const ACCENT_BORDER: Color32 = Color32::from_rgba_premultiplied(118, 185, 0, 140);
const PANEL_BG: Color32 = Color32::from_rgba_premultiplied(11, 14, 17, 232);
const CARD_BG: Color32 = Color32::from_rgba_premultiplied(20, 25, 30, 210);
const CARD_BORDER: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 20);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 245, 248);
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 158, 170);
const WARN_AMBER: Color32 = Color32::from_rgb(245, 176, 65);
const DANGER_RED: Color32 = Color32::from_rgb(235, 87, 87);
const BACKDROP_SCRIM: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 95);

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = PANEL_BG;
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.extreme_bg_color = Color32::from_rgba_premultiplied(8, 10, 12, 220);
    visuals.faint_bg_color = CARD_BG;
    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.inactive.bg_fill = Color32::from_rgba_premultiplied(32, 38, 46, 220);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.hovered.bg_fill = Color32::from_rgba_premultiplied(46, 54, 64, 240);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::BLACK);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.window_stroke = Stroke::new(1.0, CARD_BORDER);
    ctx.set_visuals(visuals);
}

pub fn render_overlay(ui: &mut egui::Ui, state: &mut JsFrameGenState) {
    let ctx = ui.ctx().clone();
    if state.overlay_open {
        render_backdrop_scrim(ui);
        render_top_pill(&ctx, state);
        render_sidebar(&ctx, state);
    }

    if state.show_hud {
        render_fps_hud(&ctx, state);
    }
}

fn render_backdrop_scrim(ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(BACKDROP_SCRIM))
        .show(ui, |_ui| {});
}

fn render_top_pill(ctx: &egui::Context, state: &mut JsFrameGenState) {
    egui::Area::new(egui::Id::unique("jsframegen_top_pill"))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 20.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(PANEL_BG)
                .stroke(Stroke::new(1.0, CARD_BORDER))
                .corner_radius(CornerRadius::same(99))
                .inner_margin(Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;

                        // Active status dot
                        let dot_color = if state.fg_enabled { ACCENT } else { WARN_AMBER };
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dot_rect.center(), 4.0, dot_color);

                        ui.label(
                            egui::RichText::new("JSFrameGen")
                                .font(FontId::proportional(13.5))
                                .strong()
                                .color(TEXT_PRIMARY),
                        );

                        ui.separator();

                        ui.label(
                            egui::RichText::new(if state.fg_enabled {
                                format!("FG {}", state.multiplier.label())
                            } else {
                                "FG STANDBY".to_owned()
                            })
                            .font(FontId::proportional(12.0))
                            .strong()
                            .color(if state.fg_enabled { ACCENT } else { TEXT_MUTED }),
                        );

                        ui.separator();

                        ui.label(
                            egui::RichText::new(format!("{:.0} FPS", state.current_fps))
                                .font(FontId::monospace(12.5))
                                .color(TEXT_PRIMARY),
                        );

                        ui.separator();

                        let close_btn = egui::Button::new(
                            egui::RichText::new("Tutup (Win+J)")
                                .font(FontId::proportional(11.5))
                                .color(TEXT_MUTED),
                        )
                        .fill(Color32::from_rgba_premultiplied(255, 255, 255, 14))
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(99));

                        if ui.add(close_btn).clicked() {
                            state.overlay_open = false;
                        }
                    });
                });
        });
}

fn render_sidebar(ctx: &egui::Context, state: &mut JsFrameGenState) {
    let screen_height = ctx.content_rect().height();
    let max_h = (screen_height - 96.0).max(460.0).min(680.0);

    egui::Area::new(egui::Id::unique("jsframegen_sidebar"))
        .anchor(Align2::LEFT_TOP, Vec2::new(24.0, 24.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(PANEL_BG)
                .stroke(Stroke::new(1.0, CARD_BORDER))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::same(18))
                .show(ui, |ui| {
                    ui.set_width(332.0);
                    ui.set_max_height(max_h);

                    // Header
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("JSFrameGen")
                                        .font(FontId::proportional(22.0))
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                badge(ui, "OVERLAY", ACCENT_SOFT, ACCENT);
                            });
                            ui.label(
                                egui::RichText::new("Tahap 1 • Lightweight Rust FrameGen")
                                    .font(FontId::proportional(11.5))
                                    .color(TEXT_MUTED),
                            );
                        });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let status_color = if state.fg_enabled { ACCENT } else { TEXT_MUTED };
                            badge(
                                ui,
                                if state.fg_enabled { "SIAP" } else { "OFF" },
                                if state.fg_enabled {
                                    ACCENT_SOFT
                                } else {
                                    Color32::from_rgba_premultiplied(255, 255, 255, 16)
                                },
                                status_color,
                            );
                        });
                    });

                    ui.add_space(14.0);

                    // Tab bar
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        tab_button(ui, state, SidebarTab::FrameGen, "Frame Gen");
                        tab_button(ui, state, SidebarTab::Hud, "HUD");
                        tab_button(ui, state, SidebarTab::System, "Sistem");
                    });

                    ui.add_space(14.0);

                    egui::ScrollArea::vertical()
                        .max_height(max_h - 165.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| match state.active_tab {
                            SidebarTab::FrameGen => render_framegen_tab(ui, state),
                            SidebarTab::Hud => render_hud_tab(ui, state),
                            SidebarTab::System => render_system_tab(ui, state),
                        });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // Footer keycap hint
                    ui.horizontal(|ui| {
                        keycap(ui, "Win");
                        ui.label(
                            egui::RichText::new("+")
                                .font(FontId::proportional(11.0))
                                .color(TEXT_MUTED),
                        );
                        keycap(ui, "J");
                        ui.label(
                            egui::RichText::new("Tampilkan / sembunyikan overlay")
                                .font(FontId::proportional(11.5))
                                .color(TEXT_MUTED),
                        );
                    });
                });
        });
}

fn render_framegen_tab(ui: &mut egui::Ui, state: &mut JsFrameGenState) {
    // Master Toggle Card
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new("Frame Generation")
                        .font(FontId::proportional(14.5))
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.label(
                    egui::RichText::new(if state.fg_enabled {
                        "Mode pratinjau aktif (engine masuk Tahap 2-3)"
                    } else {
                        "Klik untuk aktifkan preset FrameGen"
                    })
                    .font(FontId::proportional(11.0))
                    .color(TEXT_MUTED),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.fg_enabled);
            });
        });
    });

    ui.add_space(10.0);

    // Multiplier selector
    card(ui, |ui| {
        section_label(ui, "MULTIPLIER FRAME");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for mult in Multiplier::ALL {
                let selected = state.multiplier == mult;
                let btn = egui::Button::new(
                    egui::RichText::new(mult.label())
                        .font(FontId::proportional(14.0))
                        .strong()
                        .color(if selected { Color32::BLACK } else { TEXT_PRIMARY }),
                )
                .min_size(Vec2::new(88.0, 36.0))
                .fill(if selected {
                    ACCENT
                } else {
                    Color32::from_rgba_premultiplied(255, 255, 255, 14)
                })
                .stroke(if selected {
                    Stroke::new(1.0, ACCENT)
                } else {
                    Stroke::new(1.0, CARD_BORDER)
                })
                .corner_radius(CornerRadius::same(10));

                if ui.add(btn).clicked() {
                    state.multiplier = mult;
                }
            }
        });
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!(
                "Estimasi output: {:.0} FPS → {:.0} FPS",
                state.current_fps,
                state.estimated_output_fps()
            ))
            .font(FontId::monospace(11.5))
            .color(if state.fg_enabled { ACCENT } else { TEXT_MUTED }),
        );
    });

    ui.add_space(10.0);

    // Flow Quality
    card(ui, |ui| {
        section_label(ui, "KUALITAS OPTICAL FLOW");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for q in FlowQuality::ALL {
                let selected = state.flow_quality == q;
                let btn = egui::Button::new(
                    egui::RichText::new(q.label())
                        .font(FontId::proportional(12.0))
                        .strong()
                        .color(if selected { ACCENT } else { TEXT_PRIMARY }),
                )
                .min_size(Vec2::new(90.0, 30.0))
                .fill(if selected {
                    ACCENT_SOFT
                } else {
                    Color32::from_rgba_premultiplied(255, 255, 255, 10)
                })
                .stroke(Stroke::new(
                    1.0,
                    if selected { ACCENT_BORDER } else { CARD_BORDER },
                ))
                .corner_radius(CornerRadius::same(8));

                if ui.add(btn).clicked() {
                    state.flow_quality = q;
                }
            }
        });
        ui.add_space(5.0);
        ui.label(
            egui::RichText::new(state.flow_quality.desc())
                .font(FontId::proportional(11.0))
                .color(TEXT_MUTED),
        );
    });

    ui.add_space(10.0);

    // Sharpening & Pacing
    card(ui, |ui| {
        section_label(ui, "SHARPENING & PACING");
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("CAS Sharpening")
                    .font(FontId::proportional(12.5))
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{:.0}%", state.sharpening * 100.0))
                        .font(FontId::monospace(12.0))
                        .color(ACCENT),
                );
            });
        });
        ui.add(
            egui::Slider::new(&mut state.sharpening, 0.0..=1.0)
                .show_value(false)
                .trailing_fill(true),
        );

        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Low-Latency Pacing")
                    .font(FontId::proportional(12.5))
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.low_latency_pacing);
            });
        });

        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Batas Base FPS")
                    .font(FontId::proportional(12.5))
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let current_label = if state.target_fps_cap == 0 {
                    "Auto".to_owned()
                } else {
                    format!("{} FPS", state.target_fps_cap)
                };
                egui::ComboBox::from_id_salt("jsframegen_fps_cap")
                    .selected_text(current_label)
                    .width(96.0)
                    .show_ui(ui, |ui| {
                        for cap in [0u32, 30, 45, 60, 72, 90, 120] {
                            let label = if cap == 0 {
                                "Auto".to_owned()
                            } else {
                                format!("{cap} FPS")
                            };
                            ui.selectable_value(&mut state.target_fps_cap, cap, label);
                        }
                    });
            });
        });
    });

    ui.add_space(10.0);

    // Upcoming capture status
    card(ui, |ui| {
        ui.horizontal(|ui| {
            section_label(ui, "TARGET CAPTURE");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                badge(
                    ui,
                    "TAHAP 2",
                    Color32::from_rgba_premultiplied(245, 176, 65, 32),
                    WARN_AMBER,
                );
            });
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(
                "Windows.Graphics.Capture (zero-copy) akan dihubungkan di Tahap 2 untuk menangkap jendela game borderless.",
            )
            .font(FontId::proportional(11.5))
            .color(TEXT_MUTED),
        );
    });
}

fn render_hud_tab(ui: &mut egui::Ui, state: &mut JsFrameGenState) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Tampilkan FPS HUD")
                        .font(FontId::proportional(14.0))
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.label(
                    egui::RichText::new("Tetap muncul saat overlay ditutup (click-through)")
                        .font(FontId::proportional(11.0))
                        .color(TEXT_MUTED),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.show_hud);
            });
        });
    });

    ui.add_space(10.0);

    card(ui, |ui| {
        section_label(ui, "POSISI SUDUT HUD");
        ui.add_space(8.0);
        egui::Grid::new("hud_pos_grid")
            .num_columns(2)
            .spacing(Vec2::new(8.0, 8.0))
            .show(ui, |ui| {
                for (idx, pos) in HudPosition::ALL.iter().enumerate() {
                    let selected = state.hud_position == *pos;
                    let btn = egui::Button::new(
                        egui::RichText::new(pos.label())
                            .font(FontId::proportional(12.0))
                            .color(if selected { ACCENT } else { TEXT_PRIMARY }),
                    )
                    .min_size(Vec2::new(136.0, 34.0))
                    .fill(if selected {
                        ACCENT_SOFT
                    } else {
                        Color32::from_rgba_premultiplied(255, 255, 255, 10)
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if selected { ACCENT_BORDER } else { CARD_BORDER },
                    ))
                    .corner_radius(CornerRadius::same(8));

                    if ui.add(btn).clicked() {
                        state.hud_position = *pos;
                    }
                    if idx % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    });

    ui.add_space(10.0);

    card(ui, |ui| {
        section_label(ui, "ELEMEN HUD");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Grafik Frame Time")
                    .font(FontId::proportional(12.5))
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.hud_show_graph);
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Estimasi Output FPS")
                    .font(FontId::proportional(12.5))
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.hud_show_estimated_fps);
            });
        });
    });
}

fn render_system_tab(ui: &mut egui::Ui, state: &mut JsFrameGenState) {
    card(ui, |ui| {
        section_label(ui, "STATUS OVERLAY WINDOWS");
        ui.add_space(8.0);

        status_row(
            ui,
            "Hotkey Global",
            &state.hotkey_status,
            if state.hotkey_active {
                ACCENT
            } else {
                WARN_AMBER
            },
        );
        ui.add_space(6.0);
        status_row(
            ui,
            "Anti-Loop Capture",
            if state.capture_excluded {
                "WDA_EXCLUDEFROMCAPTURE aktif"
            } else {
                "Tidak aktif"
            },
            if state.capture_excluded {
                ACCENT
            } else {
                WARN_AMBER
            },
        );
        ui.add_space(6.0);
        status_row(ui, "Backend GPU", "wgpu (DX12 / Vulkan)", TEXT_PRIMARY);
        ui.add_space(6.0);
        status_row(ui, "Mode Window", "Borderless Topmost Transparan", TEXT_PRIMARY);
    });

    ui.add_space(10.0);

    card(ui, |ui| {
        section_label(ui, "AKSI CEPAT");
        ui.add_space(8.0);

        let hide_btn = egui::Button::new(
            egui::RichText::new("Masuk Mode Click-Through (Win+J)")
                .font(FontId::proportional(12.5))
                .color(TEXT_PRIMARY),
        )
        .min_size(Vec2::new(ui.available_width(), 34.0))
        .fill(Color32::from_rgba_premultiplied(255, 255, 255, 16))
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .corner_radius(CornerRadius::same(8));
        if ui.add(hide_btn).clicked() {
            state.overlay_open = false;
        }

        ui.add_space(8.0);

        let exit_btn = egui::Button::new(
            egui::RichText::new("Keluar JSFrameGen")
                .font(FontId::proportional(12.5))
                .strong()
                .color(DANGER_RED),
        )
        .min_size(Vec2::new(ui.available_width(), 34.0))
        .fill(Color32::from_rgba_premultiplied(235, 87, 87, 26))
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgba_premultiplied(235, 87, 87, 110),
        ))
        .corner_radius(CornerRadius::same(8));
        if ui.add(exit_btn).clicked() {
            state.should_exit = true;
        }
    });
}

fn render_fps_hud(ctx: &egui::Context, state: &JsFrameGenState) {
    let (anchor, offset) = match state.hud_position {
        HudPosition::TopLeft => (Align2::LEFT_TOP, Vec2::new(20.0, 20.0)),
        HudPosition::TopRight => (Align2::RIGHT_TOP, Vec2::new(-20.0, 20.0)),
        HudPosition::BottomLeft => (Align2::LEFT_BOTTOM, Vec2::new(20.0, -20.0)),
        HudPosition::BottomRight => (Align2::RIGHT_BOTTOM, Vec2::new(-20.0, -20.0)),
    };

    // Avoid overlapping sidebar when open in TopLeft
    let effective_offset = if state.overlay_open && state.hud_position == HudPosition::TopLeft {
        Vec2::new(392.0, 20.0)
    } else {
        offset
    };

    egui::Area::new(egui::Id::unique("jsframegen_fps_hud"))
        .anchor(anchor, effective_offset)
        .interactable(false)
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(Color32::from_rgba_premultiplied(10, 13, 16, 205))
                .stroke(Stroke::new(1.0, CARD_BORDER))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new("JSFrameGen")
                                    .font(FontId::proportional(11.0))
                                    .strong()
                                    .color(ACCENT),
                            );
                            ui.label(
                                egui::RichText::new(format!("{:.0} FPS", state.current_fps))
                                    .font(FontId::monospace(13.0))
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.label(
                                egui::RichText::new(format!("{:.1} ms", state.current_frame_ms))
                                    .font(FontId::monospace(11.0))
                                    .color(TEXT_MUTED),
                            );
                        });

                        if state.hud_show_estimated_fps {
                            ui.label(
                                egui::RichText::new(if state.fg_enabled {
                                    format!(
                                        "FG {} • Est. {:.0} FPS",
                                        state.multiplier.label(),
                                        state.estimated_output_fps()
                                    )
                                } else {
                                    "FG OFF • Win+J".to_owned()
                                })
                                .font(FontId::proportional(10.5))
                                .color(if state.fg_enabled { ACCENT } else { TEXT_MUTED }),
                            );
                        }

                        if state.hud_show_graph {
                            draw_frametime_sparkline(ui, state);
                        }
                    });
                });
        });
}

fn draw_frametime_sparkline(ui: &mut egui::Ui, state: &JsFrameGenState) {
    let desired = Vec2::new(148.0, 22.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(
        rect,
        CornerRadius::same(4),
        Color32::from_rgba_premultiplied(255, 255, 255, 10),
    );

    if state.frame_times_ms.len() < 2 {
        return;
    }

    let max_ms = 50.0_f32;
    let n = state.frame_times_ms.len() as f32;
    let points: Vec<Pos2> = state
        .frame_times_ms
        .iter()
        .enumerate()
        .map(|(i, ms)| {
            let x = rect.left() + (i as f32 / (n - 1.0)) * rect.width();
            let norm = (ms / max_ms).clamp(0.05, 1.0);
            let y = rect.bottom() - norm * (rect.height() - 4.0) - 2.0;
            Pos2::new(x, y)
        })
        .collect();

    painter.add(egui::Shape::line(points, Stroke::new(1.5, ACCENT)));
}

fn card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::NONE
        .fill(CARD_BG)
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .font(FontId::proportional(10.5))
            .strong()
            .color(TEXT_MUTED),
    );
}

fn badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .font(FontId::proportional(10.0))
                    .strong()
                    .color(fg),
            );
        });
}

fn keycap(ui: &mut egui::Ui, text: &str) {
    Frame::NONE
        .fill(Color32::from_rgba_premultiplied(255, 255, 255, 18))
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgba_premultiplied(255, 255, 255, 45),
        ))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .font(FontId::monospace(10.5))
                    .strong()
                    .color(TEXT_PRIMARY),
            );
        });
}

fn tab_button(ui: &mut egui::Ui, state: &mut JsFrameGenState, tab: SidebarTab, label: &str) {
    let active = state.active_tab == tab;
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .font(FontId::proportional(12.5))
            .strong()
            .color(if active { ACCENT } else { TEXT_MUTED }),
    )
    .min_size(Vec2::new(94.0, 30.0))
    .fill(if active {
        ACCENT_SOFT
    } else {
        Color32::TRANSPARENT
    })
    .stroke(Stroke::new(
        1.0,
        if active {
            ACCENT_BORDER
        } else {
            Color32::TRANSPARENT
        },
    ))
    .corner_radius(CornerRadius::same(8));

    if ui.add(btn).clicked() {
        state.active_tab = tab;
    }
}

fn status_row(ui: &mut egui::Ui, label: &str, value: &str, value_color: Color32) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(label)
                .font(FontId::proportional(12.0))
                .color(TEXT_MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                egui::RichText::new(value)
                    .font(FontId::monospace(11.0))
                    .color(value_color),
            );
        });
    });
}

/// Custom NVIDIA-inspired smooth pill toggle switch.
fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let desired_size = Vec2::new(44.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
    let bg = Color32::from_rgb(
        egui::lerp(48.0..=118.0, how_on) as u8,
        egui::lerp(56.0..=185.0, how_on) as u8,
        egui::lerp(66.0..=0.0, how_on) as u8,
    );
    let knob_x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), how_on);

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), bg);
    painter.circle_filled(
        Pos2::new(knob_x, rect.center().y),
        9.0,
        if *on { Color32::BLACK } else { TEXT_PRIMARY },
    );

    // Unused variable guard for future focus styling
    let _: Rect = rect;

    response
}
