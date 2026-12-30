use eframe::egui::{self, Color32, RichText, Stroke, Vec2};
use std::time::{Duration, Instant};

use crate::metrics::{MetricsEngine, Snapshot};

pub struct HwPulseApp {
    engine: MetricsEngine,
    snap: Snapshot,
    last_tick: Instant,
    interval: Duration,
    always_on_top: bool,
    show_cores: bool,
    process_tab: ProcessTab,
    paused: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProcessTab {
    Cpu,
    Mem,
}

impl HwPulseApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Dark personal theme
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(18, 20, 24);
        visuals.window_fill = Color32::from_rgb(22, 24, 30);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(28, 31, 38);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(36, 40, 50);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(48, 54, 68);
        visuals.widgets.active.bg_fill = Color32::from_rgb(56, 64, 82);
        visuals.selection.bg_fill = Color32::from_rgb(40, 90, 140);
        visuals.override_text_color = Some(Color32::from_rgb(220, 225, 235));
        cc.egui_ctx.set_visuals(visuals);

        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
        cc.egui_ctx.set_style(style);

        let mut engine = MetricsEngine::new();
        // Warm-up sample so first CPU% is not 0
        std::thread::sleep(Duration::from_millis(200));
        let snap = engine.tick();

        Self {
            engine,
            snap,
            last_tick: Instant::now(),
            interval: Duration::from_millis(1000),
            always_on_top: false,
            show_cores: true,
            process_tab: ProcessTab::Cpu,
            paused: false,
        }
    }

    fn maybe_refresh(&mut self, ctx: &egui::Context) {
        if self.paused {
            return;
        }
        if self.last_tick.elapsed() >= self.interval {
            self.snap = self.engine.tick();
            self.last_tick = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

impl eframe::App for HwPulseApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.maybe_refresh(ctx);

        // Always-on-top
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
        let _ = frame; // keep signature clean

        let accent = Color32::from_rgb(80, 180, 255);
        let ok = Color32::from_rgb(80, 200, 120);
        let warn = Color32::from_rgb(230, 180, 60);
        let bad = Color32::from_rgb(230, 80, 80);
        let muted = Color32::from_rgb(140, 150, 165);

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("⚡ HWPULSE").strong().size(18.0).color(accent));
                ui.separator();
                ui.label(
                    RichText::new(format!("{}  ·  {}", self.snap.host, self.snap.os))
                        .color(muted)
                        .size(12.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .selectable_label(self.paused, if self.paused { "▶ Resume" } else { "⏸ Pause" })
                        .clicked()
                    {
                        self.paused = !self.paused;
                    }
                    ui.checkbox(&mut self.always_on_top, "Always on top");
                    ui.checkbox(&mut self.show_cores, "Per-core");
                    ui.label(
                        RichText::new(format!(
                            "{}  ·  up {}",
                            self.snap.at.format("%H:%M:%S"),
                            fmt_uptime(self.snap.uptime_s)
                        ))
                        .color(muted)
                        .monospace(),
                    );
                });
            });
            ui.add_space(2.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                // === Row 1: CPU / GPU / RAM ===
                ui.columns(3, |cols| {
                    // CPU card
                    card(&mut cols[0], "CPU", |ui| {
                        let pct = self.snap.cpu_usage;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{pct:.0}%"))
                                    .size(32.0)
                                    .strong()
                                    .color(heat_color(pct, ok, warn, bad)),
                            );
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&self.snap.cpu_brand).size(11.0).color(muted));
                                ui.label(
                                    RichText::new(format!(
                                        "{} physical · {} MHz",
                                        self.engine.physical_cores(),
                                        self.snap.cpu_freq_mhz
                                    ))
                                    .size(11.0)
                                    .color(muted),
                                );
                            });
                        });
                        bar(ui, pct / 100.0, heat_color(pct, ok, warn, bad));
                        sparkline(ui, &self.engine.hist_cpu.as_ordered(), 0.0, 100.0, accent);
                        if self.show_cores && !self.snap.cpu_per_core.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new("Cores").size(11.0).color(muted));
                            let n = self.snap.cpu_per_core.len();
                            let cols_n = 4.min(n);
                            egui::Grid::new("cores")
                                .num_columns(cols_n)
                                .spacing([6.0, 2.0])
                                .show(ui, |ui| {
                                    for (i, c) in self.snap.cpu_per_core.iter().enumerate() {
                                        ui.label(
                                            RichText::new(format!("{i:02}:{c:4.0}%"))
                                                .monospace()
                                                .size(11.0)
                                                .color(heat_color(*c, ok, warn, bad)),
                                        );
                                        if (i + 1) % cols_n == 0 {
                                            ui.end_row();
                                        }
                                    }
                                });
                        }
                    });

                    // GPU card
                    card(&mut cols[1], "GPU", |ui| {
                        let g = &self.snap.gpu;
                        if let Some(err) = &g.error {
                            ui.label(RichText::new(err).color(warn).size(12.0));
                            ui.label(
                                RichText::new("Instala/actualiza driver NVIDIA para NVML.")
                                    .color(muted)
                                    .size(11.0),
                            );
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(opt_f32(g.util_pct, "%"))
                                        .size(32.0)
                                        .strong()
                                        .color(g.util_pct.map_or(muted, |u| heat_color(u, ok, warn, bad))),
                                );
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&g.name).size(11.0).color(muted));
                                    if let (Some(u), Some(t)) = (g.mem_used_mb, g.mem_total_mb) {
                                        ui.label(
                                            RichText::new(format!("VRAM {u:.0}/{t:.0} MB"))
                                                .size(11.0)
                                                .color(muted),
                                        );
                                    }
                                });
                            });
                            if let Some(util) = g.util_pct {
                                bar(ui, util / 100.0, heat_color(util, ok, warn, bad));
                            }
                            sparkline(ui, &self.engine.hist_gpu.as_ordered(), 0.0, 100.0, Color32::from_rgb(120, 220, 140));

                            ui.add_space(4.0);
                            egui::Grid::new("gpu_stats")
                                .num_columns(2)
                                .spacing([12.0, 2.0])
                                .show(ui, |ui| {
                                    kv(ui, "Temp", opt_f32(g.temp_c, "°C"), muted, heat_temp(g.temp_c, ok, warn, bad));
                                    kv(ui, "Power", opt_f32(g.power_w, " W"), muted, accent);
                                    kv(ui, "Core", opt_u32(g.core_clock_mhz, " MHz"), muted, accent);
                                    kv(ui, "Mem clk", opt_u32(g.mem_clock_mhz, " MHz"), muted, accent);
                                    kv(ui, "Fan", opt_u32(g.fan_pct, "%"), muted, accent);
                                    if let (Some(u), Some(t)) = (g.mem_used_mb, g.mem_total_mb) {
                                        let p = if t > 0.0 { (u / t * 100.0) as f32 } else { 0.0 };
                                        kv(ui, "VRAM%", format!("{p:.0}%"), muted, heat_color(p, ok, warn, bad));
                                    }
                                });
                            if g.temp_c.is_some() {
                                ui.label(RichText::new("GPU temp history").size(11.0).color(muted));
                                sparkline(
                                    ui,
                                    &self.engine.hist_gpu_temp.as_ordered(),
                                    20.0,
                                    100.0,
                                    Color32::from_rgb(255, 140, 80),
                                );
                            }
                        }
                    });

                    // RAM card
                    card(&mut cols[2], "MEMORY", |ui| {
                        let pct = self.snap.ram_pct;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{pct:.0}%"))
                                    .size(32.0)
                                    .strong()
                                    .color(heat_color(pct, ok, warn, bad)),
                            );
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{:.1} / {:.1} GB",
                                        self.snap.ram_used_gb, self.snap.ram_total_gb
                                    ))
                                    .size(12.0),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "Swap {:.1} / {:.1} GB",
                                        self.snap.swap_used_gb, self.snap.swap_total_gb
                                    ))
                                    .size(11.0)
                                    .color(muted),
                                );
                            });
                        });
                        bar(ui, pct / 100.0, heat_color(pct, ok, warn, bad));
                        sparkline(ui, &self.engine.hist_ram.as_ordered(), 0.0, 100.0, Color32::from_rgb(180, 140, 255));
                        ui.label(
                            RichText::new(format!("{} processes", self.snap.process_count))
                                .size(11.0)
                                .color(muted),
                        );
                    });
                });

                ui.add_space(8.0);

                // === Temps + Disks + Net ===
                ui.columns(3, |cols| {
                    card(&mut cols[0], "TEMPERATURES", |ui| {
                        if self.snap.temps.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Sin sensores ACPI del SO.\nGPU temp vía NVML arriba.\nCPU package suele requerir chipset/LHM.",
                                )
                                .color(muted)
                                .size(11.0),
                            );
                        } else {
                            for t in &self.snap.temps {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&t.label).size(12.0));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!("{:.0} °C", t.celsius))
                                                    .strong()
                                                    .color(heat_temp(Some(t.celsius), ok, warn, bad)),
                                            );
                                        },
                                    );
                                });
                            }
                        }
                    });

                    card(&mut cols[1], "DISKS", |ui| {
                        for d in &self.snap.disks {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{} ({})", d.mount, d.fs))
                                        .size(12.0)
                                        .strong(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{:.0}/{:.0} GB  {:.0}%",
                                                d.used_gb, d.total_gb, d.used_pct
                                            ))
                                            .monospace()
                                            .size(11.0)
                                            .color(heat_color(d.used_pct, ok, warn, bad)),
                                        );
                                    },
                                );
                            });
                            bar(ui, d.used_pct / 100.0, heat_color(d.used_pct, ok, warn, bad));
                        }
                    });

                    card(&mut cols[2], "NETWORK", |ui| {
                        let active: Vec<_> = self
                            .snap
                            .nets
                            .iter()
                            .filter(|n| n.rx_bps + n.tx_bps > 0.0 || n.rx_total + n.tx_total > 0)
                            .take(6)
                            .collect();
                        if active.is_empty() {
                            ui.label(RichText::new("Sin tráfico aún…").color(muted));
                        }
                        for n in active {
                            ui.label(RichText::new(&n.name).size(11.0).color(muted));
                            ui.label(
                                RichText::new(format!(
                                    "↓ {}/s   ↑ {}/s",
                                    fmt_bytes(n.rx_bps),
                                    fmt_bytes(n.tx_bps)
                                ))
                                .monospace()
                                .size(12.0),
                            );
                        }
                    });
                });

                ui.add_space(8.0);

                // === Processes ===
                card(ui, "TOP PROCESSES", |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.process_tab, ProcessTab::Cpu, "By CPU");
                        ui.selectable_value(&mut self.process_tab, ProcessTab::Mem, "By RAM");
                    });
                    ui.separator();
                    let rows = match self.process_tab {
                        ProcessTab::Cpu => &self.snap.top_cpu,
                        ProcessTab::Mem => &self.snap.top_mem,
                    };
                    egui::Grid::new("procs")
                        .num_columns(4)
                        .striped(true)
                        .spacing([16.0, 3.0])
                        .min_col_width(40.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new("PID").strong().color(muted));
                            ui.label(RichText::new("Name").strong().color(muted));
                            ui.label(RichText::new("CPU%").strong().color(muted));
                            ui.label(RichText::new("RAM MB").strong().color(muted));
                            ui.end_row();
                            for p in rows {
                                ui.label(RichText::new(format!("{}", p.pid)).monospace().size(12.0));
                                ui.label(RichText::new(&p.name).size(12.0));
                                ui.label(
                                    RichText::new(format!("{:.1}", p.cpu_pct))
                                        .monospace()
                                        .color(heat_color(p.cpu_pct.min(100.0), ok, warn, bad)),
                                );
                                ui.label(
                                    RichText::new(format!("{:.0}", p.mem_mb))
                                        .monospace()
                                        .color(accent),
                                );
                                ui.end_row();
                            }
                        });
                });

                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Personal · local only · no network · NVIDIA via NVML · refresh ~1s",
                    )
                    .size(10.0)
                    .color(muted),
                );
            });
        });
    }
}

fn card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .fill(Color32::from_rgb(26, 29, 36))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(45, 50, 62)))
        .corner_radius(8.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.label(
                RichText::new(title)
                    .size(12.0)
                    .strong()
                    .color(Color32::from_rgb(160, 175, 200)),
            );
            ui.add_space(4.0);
            add(ui);
        });
}

fn bar(ui: &mut egui::Ui, frac: f32, color: Color32) {
    let frac = frac.clamp(0.0, 1.0);
    let desired = Vec2::new(ui.available_width(), 8.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, Color32::from_rgb(35, 40, 50));
    let mut fill = rect;
    fill.set_width(rect.width() * frac);
    painter.rect_filled(fill, 3.0, color);
}

fn sparkline(ui: &mut egui::Ui, data: &[f32], y_min: f32, y_max: f32, color: Color32) {
    if data.len() < 2 {
        return;
    }
    let height = 40.0;
    let desired = Vec2::new(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, Color32::from_rgb(20, 22, 28));

    let range = (y_max - y_min).max(1.0);
    let n = data.len().saturating_sub(1) as f32;
    let mut points = Vec::with_capacity(data.len());
    for (i, v) in data.iter().enumerate() {
        let x = rect.left() + (i as f32 / n) * rect.width();
        let t = ((*v - y_min) / range).clamp(0.0, 1.0);
        let y = rect.bottom() - t * rect.height();
        points.push(egui::pos2(x, y));
    }
    for w in points.windows(2) {
        painter.line_segment([w[0], w[1]], Stroke::new(1.5_f32, color));
    }
}

fn kv(ui: &mut egui::Ui, k: &str, v: String, muted: Color32, val_color: Color32) {
    ui.label(RichText::new(k).size(11.0).color(muted));
    ui.label(RichText::new(v).size(12.0).strong().color(val_color));
    ui.end_row();
}

fn heat_color(pct: f32, ok: Color32, warn: Color32, bad: Color32) -> Color32 {
    if pct >= 90.0 {
        bad
    } else if pct >= 70.0 {
        warn
    } else {
        ok
    }
}

fn heat_temp(t: Option<f32>, ok: Color32, warn: Color32, bad: Color32) -> Color32 {
    match t {
        Some(c) if c >= 85.0 => bad,
        Some(c) if c >= 70.0 => warn,
        Some(_) => ok,
        None => Color32::GRAY,
    }
}

fn opt_f32(v: Option<f32>, unit: &str) -> String {
    v.map(|x| format!("{x:.0}{unit}")).unwrap_or_else(|| "—".into())
}

fn opt_u32(v: Option<u32>, unit: &str) -> String {
    v.map(|x| format!("{x}{unit}")).unwrap_or_else(|| "—".into())
}

fn fmt_bytes(bps: f64) -> String {
    if bps >= 1_073_741_824.0 {
        format!("{:.1} GB", bps / 1_073_741_824.0)
    } else if bps >= 1_048_576.0 {
        format!("{:.1} MB", bps / 1_048_576.0)
    } else if bps >= 1024.0 {
        format!("{:.0} KB", bps / 1024.0)
    } else {
        format!("{bps:.0} B")
    }
}

fn fmt_uptime(secs: u64) -> String {
    let d = secs / 86400;
    let h = (secs % 86400) / 3600;
    let m = (secs % 3600) / 60;
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}
