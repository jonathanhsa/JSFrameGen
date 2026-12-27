use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Sense,
    Stroke, StrokeKind, Vec2,
};

use crate::gpu_fg::GpuFrameGen;
use crate::state::{FlowQuality, HudPosition, JsFrameGenState, Multiplier, SidebarTab};

// Design tokens from "Sistem visual" handoff (exact RGBA; translucent values premultiplied)
const ACCENT: Color32 = Color32::from_rgb(165, 230, 80); // #A5E650
const ACCENT_SOFT: Color32 = Color32::from_rgb(34, 48, 25); // #223019
const ACCENT_BORDER: Color32 = Color32::from_rgb(85, 115, 50); // #557332
const PANEL_BG: Color32 = Color32::from_rgba_premultiplied(11, 13, 16, 245); // #0B0E11 @ a245
const HUD_BG: Color32 = Color32::from_rgba_premultiplied(11, 14, 16, 247); // #0B0E11 @ a247
const CARD_BG: Color32 = Color32::from_rgb(21, 27, 34); // #151B22
const CARD_WELL: Color32 = Color32::from_rgba_premultiplied(9, 12, 14, 210); // #0B0E11 @ a210
const HAIRLINE: Color32 = Color32::from_rgb(48, 57, 67); // #303943
const HAIRLINE_SOFT: Color32 = Color32::from_rgba_premultiplied(32, 38, 45, 170); // #303943 @ a170
const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 245, 248); // #F2F5F8
const TEXT_MUTED: Color32 = Color32::from_rgb(168, 179, 191); // #A8B3BF
const WARN_AMBER: Color32 = Color32::from_rgb(245, 176, 65); // #F5B041
const WARN_SOFT: Color32 = Color32::from_rgb(58, 41, 14);
const WARN_BORDER: Color32 = Color32::from_rgb(128, 92, 30);
const DANGER_RED: Color32 = Color32::from_rgb(255, 129, 129); // #FF8181
const DANGER_SOFT: Color32 = Color32::from_rgb(54, 24, 24);
const DANGER_BORDER: Color32 = Color32::from_rgb(116, 48, 48);

pub const SIDEBAR_WIDTH: f32 = 352.0;
pub const HUD_WIDTH: f32 = 188.0;
const TOP_PILL_WIDTH: f32 = 336.0;
const TOP_PILL_HEIGHT: f32 = 42.0;

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = PANEL_BG;
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.extreme_bg_color = CARD_WELL;
    visuals.faint_bg_color = CARD_BG;
    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_BORDER);

    visuals.widgets.inactive.bg_fill = CARD_WELL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, HAIRLINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(30, 38, 48, 255);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(76, 90, 106));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, HAIRLINE_SOFT);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);

    visuals.window_corner_radius = CornerRadius::same(16);
    visuals.window_stroke = Stroke::new(1.0, HAIRLINE);
    ctx.set_visuals(visuals);
}

fn layout_inset(mon_h: f32) -> f32 {
    if mon_h <= 760.0 {
        16.0
    } else {
        24.0
    }
}

/// Renders JSFrameGen as 3 tiny, independent floating OS windows:
/// - Root window: Sidebar (hidden completely when Win+J closes it)
/// - Viewport 1: Top quick pill (only shown when overlay is open)
/// - Viewport 2: Compact click-through FPS HUD (always in chosen corner)
///
/// Zero fullscreen canvas = ZERO black/gray screen on any GPU or Windows build!
pub fn render_multi_window_overlay(
    ui: &mut egui::Ui,
    state: &mut JsFrameGenState,
    preview_tex: Option<&egui::TextureHandle>,
    gpu_fg: &GpuFrameGen,
    output_rect: Option<(f32, f32, f32, f32)>,
    monitor: (f32, f32),
) {
    let ctx = ui.ctx().clone();
    let (mon_w, mon_h) = monitor;
    let inset = layout_inset(mon_h);

    // Render click-through GPU FrameGen output FIRST (below HUD / Top Pill / Sidebar)
    if state.fg_running() && state.show_output_overlay {
        if let Some(rect) = output_rect {
            render_output_viewport(&ctx, gpu_fg, rect, state.sharpening, state.flow_quality);
        }
    }

    if state.overlay_open {
        render_sidebar_contents(ui, state, preview_tex);
        render_top_pill_viewport(&ctx, state, mon_w, inset);
    }

    if state.show_hud {
        render_hud_viewport(&ctx, state, mon_w, mon_h, inset);
    }
}

/// Click-through GPU presentation viewport aligned over the captured target window.
/// Runs our GLSL motion-compensated interpolation + CAS sharpening shader directly on the GPU!
fn render_output_viewport(
    ctx: &egui::Context,
    gpu_fg: &GpuFrameGen,
    rect: (f32, f32, f32, f32),
    sharpening: f32,
    quality: FlowQuality,
) {
    let (x, y, w, h) = rect;
    let builder = egui::ViewportBuilder::default()
        .with_title("JSFrameGen Output")
        .with_position([x, y])
        .with_inner_size([w.max(64.0), h.max(64.0)])
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_mouse_passthrough(true);

    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("jsframegen_output_vp"),
        builder,
        |vp_ui, _class| {
            egui::CentralPanel::default()
                .frame(Frame::NONE.fill(Color32::BLACK))
                .show(vp_ui, |ui| {
                    let (paint_rect, _) =
                        ui.allocate_exact_size(ui.available_size(), Sense::hover());
                    ui.painter().add(gpu_fg.paint_callback(paint_rect, sharpening, quality));
                });
        },
    );
}

fn render_top_pill_viewport(
    ctx: &egui::Context,
    state: &mut JsFrameGenState,
    mon_w: f32,
    inset: f32,
) {
    let x = ((mon_w - TOP_PILL_WIDTH) * 0.5).max(inset);
    let builder = egui::ViewportBuilder::default()
        .with_title("JSFrameGen Bar")
        .with_position([x, inset])
        .with_inner_size([TOP_PILL_WIDTH, TOP_PILL_HEIGHT])
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false);

    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("jsframegen_top_pill_vp"),
        builder,
        |vp_ui, _class| {
            egui::CentralPanel::default()
                .frame(
                    Frame::NONE
                        .fill(PANEL_BG)
                        .stroke(Stroke::new(1.0, HAIRLINE))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin {
                            left: 14,
                            right: 10,
                            top: 6,
                            bottom: 6,
                        }),
                )
                .show(vp_ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;

                        let dot_color = if state.fg_enabled { ACCENT } else { WARN_AMBER };
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dot_rect.center(), 3.5, dot_color);

                        ui.label(
                            egui::RichText::new("JSFrameGen")
                                .font(FontId::proportional(13.0))
                                .strong()
                                .color(TEXT_PRIMARY),
                        );

                        if state.fg_enabled {
                            pill_badge(
                                ui,
                                &format!("FG {}", state.multiplier.label()),
                                ACCENT_SOFT,
                                ACCENT_BORDER,
                                ACCENT,
                            );
                        } else {
                            pill_badge(ui, "FG OFF", WARN_SOFT, WARN_BORDER, WARN_AMBER);
                        }

                        ui.label(
                            egui::RichText::new(if state.fg_running() && state.output_fps > 1.0 {
                                format!("{:.0}>{:.0} FPS", state.base_fps(), state.output_fps)
                            } else {
                                format!("{:.0} FPS", state.display_fps())
                            })
                            .font(FontId::monospace(12.0))
                            .strong()
                            .color(TEXT_PRIMARY),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (close_rect, close_resp) =
                                ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                            let bg = if close_resp.hovered() {
                                Color32::from_rgba_unmultiplied(48, 57, 67, 255)
                            } else {
                                CARD_BG
                            };
                            ui.painter().circle_filled(close_rect.center(), 12.0, bg);
                            ui.painter().circle_stroke(
                                close_rect.center(),
                                12.0,
                                Stroke::new(1.0, HAIRLINE),
                            );
                            let c = close_rect.center();
                            let s = 3.5;
                            let x_stroke = Stroke::new(
                                1.5,
                                if close_resp.hovered() {
                                    Color32::WHITE
                                } else {
                                    TEXT_MUTED
                                },
                            );
                            ui.painter().line_segment(
                                [Pos2::new(c.x - s, c.y - s), Pos2::new(c.x + s, c.y + s)],
                                x_stroke,
                            );
                            ui.painter().line_segment(
                                [Pos2::new(c.x + s, c.y - s), Pos2::new(c.x - s, c.y + s)],
                                x_stroke,
                            );

                            if close_resp.clicked() {
                                state.overlay_open = false;
                            }
                        });
                    });
                });
        },
    );
}

fn render_sidebar_contents(
    ui: &mut egui::Ui,
    state: &mut JsFrameGenState,
    preview_tex: Option<&egui::TextureHandle>,
) {
    let total_h = ui.ctx().content_rect().height();
    egui::CentralPanel::default()
        .frame(
            Frame::NONE
                .fill(PANEL_BG)
                .stroke(Stroke::new(1.0, HAIRLINE))
                .inner_margin(Margin::same(16)),
        )
        .show(ui, |ui| {
            // Header with vector overlapping-frame logo
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        draw_brand_mark(ui, 16.0);
                        ui.label(
                            egui::RichText::new("JSFrameGen")
                                .font(FontId::proportional(19.0))
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            egui::RichText::new("OVERLAY")
                                .font(FontId::proportional(10.0))
                                .strong()
                                .color(ACCENT),
                        );
                        ui.label(
                            egui::RichText::new("Tahap 3b · GPU GLSL")
                                .font(FontId::proportional(11.0))
                                .color(TEXT_MUTED),
                        );
                    });
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if state.fg_enabled {
                        pill_badge(ui, "AKTIF", ACCENT_SOFT, ACCENT_BORDER, ACCENT);
                    } else {
                        pill_badge(ui, "OFF", CARD_BG, HAIRLINE, TEXT_MUTED);
                    }
                });
            });

            ui.add_space(12.0);

            // Tab bar (3 equal pills)
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let tab_w = (ui.available_width() - 12.0) / 3.0;
                tab_button(ui, state, SidebarTab::FrameGen, "Frame Gen", tab_w);
                tab_button(ui, state, SidebarTab::Hud, "HUD", tab_w);
                tab_button(ui, state, SidebarTab::System, "Sistem", tab_w);
            });

            ui.add_space(12.0);

            let scroll_h = (total_h - 172.0).max(200.0);
            egui::ScrollArea::vertical()
                .max_height(scroll_h)
                .auto_shrink([false, true])
                .show(ui, |ui| match state.active_tab {
                    SidebarTab::FrameGen => render_framegen_tab(ui, state, preview_tex),
                    SidebarTab::Hud => render_hud_tab(ui, state),
                    SidebarTab::System => render_system_tab(ui, state),
                });

            ui.add_space(12.0);
            let sep_rect = ui.available_rect_before_wrap();
            ui.painter().line_segment(
                [
                    Pos2::new(sep_rect.left(), sep_rect.top()),
                    Pos2::new(sep_rect.right(), sep_rect.top()),
                ],
                Stroke::new(1.0, HAIRLINE_SOFT),
            );
            ui.add_space(10.0);

            // Footer: label left, keycaps right
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Tampilkan / sembunyikan")
                        .font(FontId::proportional(11.5))
                        .color(TEXT_MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    keycap(ui, "J");
                    ui.label(
                        egui::RichText::new("+")
                            .font(FontId::proportional(10.5))
                            .color(TEXT_MUTED),
                    );
                    keycap(ui, "Win");
                });
            });
        });
}

fn render_framegen_tab(
    ui: &mut egui::Ui,
    state: &mut JsFrameGenState,
    preview_tex: Option<&egui::TextureHandle>,
) {
    // Master Toggle Card
    let master_stroke = if state.fg_enabled {
        Stroke::new(1.0, ACCENT_BORDER)
    } else {
        Stroke::new(1.0, HAIRLINE)
    };
    card_with_stroke(ui, master_stroke, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new("Frame Generation")
                        .font(FontId::proportional(13.5))
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.label(
                    egui::RichText::new(if state.fg_running() {
                        format!(
                            "Output {:.0} FPS · Gen {:.1} ms · +{:.1} ms",
                            state.output_fps, state.fg_gen_ms, state.added_latency_ms
                        )
                    } else if state.fg_enabled {
                        "Aktif · Mulai Capture untuk generate frame".to_owned()
                    } else {
                        "Standby · Klik untuk aktifkan FrameGen".to_owned()
                    })
                    .font(FontId::proportional(11.0))
                    .color(if state.fg_running() { ACCENT } else { TEXT_MUTED }),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.fg_enabled);
            });
        });
    });

    ui.add_space(10.0);

    // Multiplier Frame
    card(ui, |ui| {
        ui.label(
            egui::RichText::new("Multiplier Frame")
                .font(FontId::proportional(12.5))
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let btn_w = (ui.available_width() - 12.0) / 3.0;
            for mult in Multiplier::ALL {
                let selected = state.multiplier == mult;
                if option_pill(ui, mult.label(), selected, Vec2::new(btn_w, 32.0)).clicked() {
                    state.multiplier = mult;
                }
            }
        });
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(format!(
                "Estimasi output: {:.0} FPS > {:.0} FPS",
                state.display_fps(),
                state.estimated_output_fps()
            ))
            .font(FontId::monospace(11.0))
            .color(if state.fg_enabled { ACCENT } else { TEXT_MUTED }),
        );
    });

    ui.add_space(10.0);

    // Kualitas Optical Flow
    card(ui, |ui| {
        ui.label(
            egui::RichText::new("Kualitas Optical Flow")
                .font(FontId::proportional(12.5))
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let btn_w = (ui.available_width() - 12.0) / 3.0;
            for q in FlowQuality::ALL {
                let selected = state.flow_quality == q;
                if option_pill(ui, q.label(), selected, Vec2::new(btn_w, 30.0)).clicked() {
                    state.flow_quality = q;
                }
            }
        });
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(state.flow_quality.desc())
                .font(FontId::proportional(11.0))
                .color(TEXT_MUTED),
        );
    });

    ui.add_space(10.0);

    // CAS Sharpening, Low-Latency Pacing & Batas Base FPS
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("CAS Sharpening")
                    .font(FontId::proportional(12.5))
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{:.0}%", state.sharpening * 100.0))
                        .font(FontId::monospace(11.5))
                        .color(ACCENT),
                );
            });
        });
        ui.add_space(4.0);
        custom_slider(ui, &mut state.sharpening);

        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Output Overlay (GPU)")
                    .font(FontId::proportional(12.5))
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.show_output_overlay);
            });
        });
        ui.label(
            egui::RichText::new("GLSL Motion-Compensated + CAS di GPU · PrintWindow anti-mirror.")
                .font(FontId::proportional(10.0))
                .color(TEXT_MUTED),
        );

        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Low-Latency Pacing")
                    .font(FontId::proportional(12.5))
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.low_latency_pacing);
            });
        });

        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Batas Base FPS")
                    .font(FontId::proportional(12.5))
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let current_label = if state.target_fps_cap == 0 {
                    "Auto".to_owned()
                } else {
                    format!("{} FPS", state.target_fps_cap)
                };
                egui::ComboBox::from_id_salt("jsframegen_fps_cap")
                    .selected_text(
                        egui::RichText::new(current_label)
                            .font(FontId::monospace(11.5))
                            .color(TEXT_PRIMARY),
                    )
                    .width(86.0)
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

    // Target Capture (Tahap 2 — Live Screen/Window Capture)
    let capture_stroke = if state.capturing {
        Stroke::new(1.0, ACCENT_BORDER)
    } else {
        Stroke::new(1.0, HAIRLINE)
    };
    card_with_stroke(ui, capture_stroke, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Target Capture")
                    .font(FontId::proportional(12.5))
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if state.capture_error.is_some() {
                    pill_badge(ui, "ERROR", DANGER_SOFT, DANGER_BORDER, DANGER_RED);
                } else if state.capturing {
                    pill_badge(ui, "LIVE", ACCENT_SOFT, ACCENT_BORDER, ACCENT);
                } else {
                    pill_badge(ui, "STANDBY", WARN_SOFT, WARN_BORDER, WARN_AMBER);
                }
            });
        });

        ui.add_space(8.0);

        // Window picker dropdown + refresh button
        ui.horizontal(|ui| {
            let selected_label = state
                .capture_targets
                .get(state.selected_target_idx)
                .map(|t| t.display_label())
                .unwrap_or_else(|| "Monitor Utama".to_owned());

            let combo_w = (ui.available_width() - 36.0).max(160.0);
            egui::ComboBox::from_id_salt("jsframegen_capture_target")
                .selected_text(
                    egui::RichText::new(selected_label)
                        .font(FontId::proportional(11.5))
                        .color(TEXT_PRIMARY),
                )
                .width(combo_w)
                .show_ui(ui, |ui| {
                    for (idx, target) in state.capture_targets.iter().enumerate() {
                        if ui
                            .selectable_value(
                                &mut state.selected_target_idx,
                                idx,
                                target.display_label(),
                            )
                            .clicked()
                            && state.capturing
                        {
                            // Restart seamlessly on new source
                            state.toggle_capture_requested = true;
                        }
                    }
                });

            let refresh_btn = egui::Button::new(
                egui::RichText::new("↻")
                    .font(FontId::proportional(13.0))
                    .color(TEXT_PRIMARY),
            )
            .min_size(Vec2::new(28.0, 24.0))
            .fill(CARD_WELL)
            .stroke(Stroke::new(1.0, HAIRLINE))
            .corner_radius(CornerRadius::same(6));
            if ui.add(refresh_btn).on_hover_text("Segarkan daftar jendela").clicked() {
                state.refresh_targets_requested = true;
            }
        });

        ui.add_space(8.0);

        // Start / Stop + Preview toggle
        ui.horizontal(|ui| {
            let btn_label = if state.capturing {
                "Hentikan Capture"
            } else {
                "Mulai Capture"
            };
            let action_btn = egui::Button::new(
                egui::RichText::new(btn_label)
                    .font(FontId::proportional(12.0))
                    .strong()
                    .color(if state.capturing { DANGER_RED } else { ACCENT }),
            )
            .min_size(Vec2::new(150.0, 30.0))
            .fill(if state.capturing { DANGER_SOFT } else { ACCENT_SOFT })
            .stroke(Stroke::new(
                1.0,
                if state.capturing {
                    DANGER_BORDER
                } else {
                    ACCENT_BORDER
                },
            ))
            .corner_radius(CornerRadius::same(8));
            if ui.add(action_btn).clicked() {
                state.toggle_capture_requested = true;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.show_capture_preview);
                ui.label(
                    egui::RichText::new("Preview")
                        .font(FontId::proportional(11.0))
                        .color(TEXT_MUTED),
                );
            });
        });

        if state.capturing {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!(
                    "{}×{} · {:.0} FPS · {:.1} ms",
                    state.capture_width, state.capture_height, state.capture_fps, state.capture_ms
                ))
                .font(FontId::monospace(10.5))
                .color(ACCENT),
            );
        }

        if let Some(err) = &state.capture_error {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(err)
                    .font(FontId::proportional(10.5))
                    .color(DANGER_RED),
            );
        }

        if state.capturing && state.show_capture_preview {
            if let Some(tex) = preview_tex {
                ui.add_space(8.0);
                let size = tex.resolution_vec2();
                let target_w = ui.available_width();
                let aspect = if size.x > 0.0 { size.y / size.x } else { 9.0 / 16.0 };
                let target_h = (target_w * aspect).clamp(90.0, 170.0);
                let image = egui::Image::new(tex)
                    .fit_to_exact_size(Vec2::new(target_w, target_h))
                    .corner_radius(CornerRadius::same(8));
                ui.add(image);
            }
        }
    });
}

fn render_hud_tab(ui: &mut egui::Ui, state: &mut JsFrameGenState) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new("Tampilkan FPS HUD")
                        .font(FontId::proportional(13.0))
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.label(
                    egui::RichText::new("Tetap tampil saat mode click-through")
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
        ui.label(
            egui::RichText::new("Posisi Sudut HUD")
                .font(FontId::proportional(12.5))
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(8.0);
        let cell_w = (ui.available_width() - 8.0) / 2.0;
        egui::Grid::new("hud_pos_grid")
            .num_columns(2)
            .spacing(Vec2::new(8.0, 8.0))
            .show(ui, |ui| {
                for (idx, pos) in HudPosition::ALL.iter().enumerate() {
                    let selected = state.hud_position == *pos;
                    if option_pill(ui, pos.label(), selected, Vec2::new(cell_w, 34.0)).clicked() {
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
        ui.label(
            egui::RichText::new("Elemen HUD")
                .font(FontId::proportional(12.5))
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Grafik Frame Time")
                    .font(FontId::proportional(12.0))
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut state.hud_show_graph);
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Estimasi Output FPS")
                    .font(FontId::proportional(12.0))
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
        ui.label(
            egui::RichText::new("Status Overlay Windows")
                .font(FontId::proportional(13.0))
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(10.0);

        // Hotkey Global
        status_block(
            ui,
            "Hotkey Global",
            if state.hotkey_active {
                ("AKTIF", ACCENT_SOFT, ACCENT_BORDER, ACCENT)
            } else {
                ("BENTROK", WARN_SOFT, WARN_BORDER, WARN_AMBER)
            },
            &state.hotkey_status,
            if state.hotkey_active {
                None
            } else {
                Some("Tutup aplikasi yang memakai Win+J, lalu coba lagi.")
            },
        );

        row_divider(ui);

        // Anti-Loop Capture
        status_block(
            ui,
            "Anti-Loop Capture",
            if state.capture_excluded {
                ("AKTIF", ACCENT_SOFT, ACCENT_BORDER, ACCENT)
            } else {
                ("PERINGATAN", WARN_SOFT, WARN_BORDER, WARN_AMBER)
            },
            if state.capture_excluded {
                "WDA_EXCLUDEFROMCAPTURE aktif"
            } else {
                "WDA_EXCLUDEFROMCAPTURE tidak aktif"
            },
            None,
        );

        row_divider(ui);

        // Backend GPU
        ui.label(
            egui::RichText::new("Backend GPU")
                .font(FontId::proportional(12.0))
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.label(
            egui::RichText::new("glow (OpenGL WGL • Transparan)")
                .font(FontId::proportional(11.0))
                .color(TEXT_MUTED),
        );

        row_divider(ui);

        // Mode Window
        ui.label(
            egui::RichText::new("Mode Window")
                .font(FontId::proportional(12.0))
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.label(
            egui::RichText::new("Multi-Window Topmost (Anti-Hitam)")
                .font(FontId::proportional(11.0))
                .color(TEXT_MUTED),
        );
    });

    ui.add_space(10.0);

    card(ui, |ui| {
        ui.label(
            egui::RichText::new("AKSI CEPAT")
                .font(FontId::proportional(10.5))
                .strong()
                .color(TEXT_MUTED),
        );
        ui.add_space(8.0);

        let hide_btn = egui::Button::new(
            egui::RichText::new("Masuk Mode Click-Through (Win+J)")
                .font(FontId::proportional(12.0))
                .strong()
                .color(TEXT_PRIMARY),
        )
        .min_size(Vec2::new(ui.available_width(), 34.0))
        .fill(CARD_WELL)
        .stroke(Stroke::new(1.0, HAIRLINE))
        .corner_radius(CornerRadius::same(8));
        if ui.add(hide_btn).clicked() {
            state.overlay_open = false;
        }

        ui.add_space(8.0);

        let exit_btn = egui::Button::new(
            egui::RichText::new("Keluar JSFrameGen")
                .font(FontId::proportional(12.0))
                .strong()
                .color(DANGER_RED),
        )
        .min_size(Vec2::new(ui.available_width(), 34.0))
        .fill(DANGER_SOFT)
        .stroke(Stroke::new(1.0, DANGER_BORDER))
        .corner_radius(CornerRadius::same(8));
        if ui.add(exit_btn).clicked() {
            state.should_exit = true;
        }
    });
}

fn render_hud_viewport(
    ctx: &egui::Context,
    state: &JsFrameGenState,
    mon_w: f32,
    mon_h: f32,
    inset: f32,
) {
    let hud_h = 80.0
        + if state.hud_show_estimated_fps { 18.0 } else { 0.0 }
        + if state.hud_show_graph { 32.0 } else { 0.0 };

    let (x, y) = match state.hud_position {
        HudPosition::TopLeft => {
            if state.overlay_open {
                (inset + SIDEBAR_WIDTH + 16.0, inset)
            } else {
                (inset, inset)
            }
        }
        HudPosition::TopRight => (mon_w - HUD_WIDTH - inset, inset),
        HudPosition::BottomLeft => (inset, mon_h - hud_h - inset),
        HudPosition::BottomRight => (mon_w - HUD_WIDTH - inset, mon_h - hud_h - inset),
    };

    let builder = egui::ViewportBuilder::default()
        .with_title("JSFrameGen HUD")
        .with_position([x.max(0.0), y.max(0.0)])
        .with_inner_size([HUD_WIDTH, hud_h])
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_mouse_passthrough(true);

    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("jsframegen_fps_hud_vp"),
        builder,
        |vp_ui, _class| {
            egui::CentralPanel::default()
                .frame(
                    Frame::NONE
                        .fill(HUD_BG)
                        .stroke(Stroke::new(1.0, HAIRLINE))
                        .inner_margin(Margin::same(12)),
                )
                .show(vp_ui, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;

                        // Top row: brand left, frame time right
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("JSFrameGen")
                                    .font(FontId::proportional(11.0))
                                    .strong()
                                    .color(ACCENT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let shown_ms = if state.capturing && state.capture_ms > 0.0 {
                                    state.capture_ms
                                } else {
                                    state.current_frame_ms
                                };
                                ui.label(
                                    egui::RichText::new(format!("{:.1} ms", shown_ms))
                                        .font(FontId::monospace(10.5))
                                        .color(TEXT_MUTED),
                                );
                            });
                        });

                        // Hero FPS readout (29 px mono)
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            ui.label(
                                egui::RichText::new(format!("{:.0}", state.display_fps()))
                                    .font(FontId::monospace(29.0))
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new("FPS")
                                    .font(FontId::monospace(11.5))
                                    .color(TEXT_MUTED),
                            );
                        });

                        if state.hud_show_estimated_fps {
                            ui.label(
                                egui::RichText::new(if state.fg_running() && state.output_fps > 1.0 {
                                    format!(
                                        "Base {:.0} · FG {} · +{:.0}ms",
                                        state.base_fps(),
                                        state.multiplier.label(),
                                        state.added_latency_ms
                                    )
                                } else if state.fg_enabled {
                                    format!(
                                        "FG {} · Est. {:.0} FPS",
                                        state.multiplier.label(),
                                        state.estimated_output_fps()
                                    )
                                } else {
                                    "FG OFF · Win+J".to_owned()
                                })
                                .font(FontId::monospace(10.0))
                                .color(if state.fg_enabled { ACCENT } else { TEXT_MUTED }),
                            );
                        }

                        if state.hud_show_graph {
                            ui.add_space(2.0);
                            draw_frametime_sparkline(ui, state);
                        }
                    });
                });
        },
    );
}

/// Overlapping dual-frame vector icon mark (matches design system spec sheet).
fn draw_brand_mark(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    let s = size * 0.66;
    let stroke = Stroke::new((size * 0.13).clamp(1.6, 3.0), ACCENT);

    let back = Rect::from_min_size(rect.min, Vec2::splat(s));
    let front = Rect::from_min_size(
        Pos2::new(rect.max.x - s, rect.max.y - s),
        Vec2::splat(s),
    );
    painter.rect_stroke(back, CornerRadius::same(2), stroke, StrokeKind::Inside);
    painter.rect_filled(front, CornerRadius::same(2), PANEL_BG);
    painter.rect_stroke(front, CornerRadius::same(2), stroke, StrokeKind::Inside);
}

fn draw_frametime_sparkline(ui: &mut egui::Ui, state: &JsFrameGenState) {
    let desired = Vec2::new(ui.available_width(), 24.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::same(6), CARD_BG);
    painter.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, HAIRLINE_SOFT), StrokeKind::Inside);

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
            let x = rect.left() + 2.0 + (i as f32 / (n - 1.0)) * (rect.width() - 4.0);
            let norm = (ms / max_ms).clamp(0.06, 0.96);
            let y = rect.bottom() - norm * (rect.height() - 5.0) - 2.5;
            Pos2::new(x, y)
        })
        .collect();

    painter.add(egui::Shape::line(points, Stroke::new(1.5, ACCENT)));
}

fn card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    card_with_stroke(ui, Stroke::new(1.0, HAIRLINE), add_contents);
}

fn card_with_stroke(ui: &mut egui::Ui, stroke: Stroke, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::NONE
        .fill(CARD_BG)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn pill_badge(ui: &mut egui::Ui, text: &str, bg: Color32, border: Color32, fg: Color32) {
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .font(FontId::proportional(9.5))
                    .strong()
                    .color(fg),
            );
        });
}

fn keycap(ui: &mut egui::Ui, text: &str) {
    Frame::NONE
        .fill(CARD_BG)
        .stroke(Stroke::new(1.0, HAIRLINE))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .font(FontId::monospace(10.5))
                    .strong()
                    .color(TEXT_PRIMARY),
            );
        });
}

fn tab_button(ui: &mut egui::Ui, state: &mut JsFrameGenState, tab: SidebarTab, label: &str, width: f32) {
    let active = state.active_tab == tab;
    if option_pill(ui, label, active, Vec2::new(width, 30.0)).clicked() {
        state.active_tab = tab;
    }
}

fn option_pill(ui: &mut egui::Ui, label: &str, active: bool, size: Vec2) -> egui::Response {
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .font(FontId::proportional(12.0))
            .strong()
            .color(if active { ACCENT } else { TEXT_PRIMARY }),
    )
    .min_size(size)
    .fill(if active { ACCENT_SOFT } else { CARD_WELL })
    .stroke(Stroke::new(
        1.0,
        if active { ACCENT_BORDER } else { HAIRLINE },
    ))
    .corner_radius(CornerRadius::same(8));
    ui.add(btn)
}

fn status_block(
    ui: &mut egui::Ui,
    title: &str,
    badge: (&str, Color32, Color32, Color32),
    subtitle: &str,
    hint: Option<&str>,
) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .font(FontId::proportional(12.0))
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            pill_badge(ui, badge.0, badge.1, badge.2, badge.3);
        });
    });
    ui.label(
        egui::RichText::new(subtitle)
            .font(FontId::proportional(11.0))
            .color(TEXT_MUTED),
    );
    if let Some(h) = hint {
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(h)
                .font(FontId::proportional(10.5))
                .color(TEXT_MUTED),
        );
    }
}

fn row_divider(ui: &mut egui::Ui) {
    ui.add_space(8.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [Pos2::new(r.left(), r.top()), Pos2::new(r.right(), r.top())],
        Stroke::new(1.0, HAIRLINE_SOFT),
    );
    ui.add_space(8.0);
}

/// Custom 38 × 22 px toggle switch matching "Sistem visual" spec.
fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let desired_size = Vec2::new(38.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let track_fill = lerp_color(CARD_WELL, ACCENT_SOFT, t);
    let track_border = lerp_color(HAIRLINE, ACCENT, t);
    let knob_color = lerp_color(TEXT_PRIMARY, ACCENT, t);
    let knob_x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(11), track_fill);
    painter.rect_stroke(rect, CornerRadius::same(11), Stroke::new(1.5, track_border), StrokeKind::Inside);
    painter.circle_filled(Pos2::new(knob_x, rect.center().y), 6.5, knob_color);

    response
}

/// Clean slim CAS sharpening slider matching "Sistem visual" spec.
fn custom_slider(ui: &mut egui::Ui, value: &mut f32) -> egui::Response {
    let desired = Vec2::new(ui.available_width(), 18.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click_and_drag());

    if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            *value = ((pos.x - rect.left() - 6.0) / (rect.width() - 12.0)).clamp(0.0, 1.0);
            response.mark_changed();
        }
    }

    let cy = rect.center().y;
    let left = rect.left() + 6.0;
    let right = rect.right() - 6.0;
    let knob_x = egui::lerp(left..=right, value.clamp(0.0, 1.0));

    let painter = ui.painter();
    let track = Rect::from_min_max(Pos2::new(left, cy - 2.0), Pos2::new(right, cy + 2.0));
    let filled = Rect::from_min_max(Pos2::new(left, cy - 2.0), Pos2::new(knob_x, cy + 2.0));
    painter.rect_filled(track, CornerRadius::same(2), HAIRLINE);
    painter.rect_filled(filled, CornerRadius::same(2), ACCENT);
    painter.circle_filled(Pos2::new(knob_x, cy), 5.5, ACCENT);

    response
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        egui::lerp(a.r() as f32..=b.r() as f32, t) as u8,
        egui::lerp(a.g() as f32..=b.g() as f32, t) as u8,
        egui::lerp(a.b() as f32..=b.b() as f32, t) as u8,
        egui::lerp(a.a() as f32..=b.a() as f32, t) as u8,
    )
}
