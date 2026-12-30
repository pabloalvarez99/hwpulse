use chrono::{DateTime, Local};
use std::time::{Duration, Instant};
use sysinfo::{
    Components, CpuRefreshKind, Disks, MemoryRefreshKind, Networks, ProcessesToUpdate, RefreshKind,
    System,
};

use crate::history::Ring;

const HIST: usize = 90;

#[derive(Clone, Debug, Default)]
pub struct GpuSnapshot {
    pub name: String,
    pub util_pct: Option<f32>,
    pub mem_used_mb: Option<f64>,
    pub mem_total_mb: Option<f64>,
    pub temp_c: Option<f32>,
    pub power_w: Option<f32>,
    pub core_clock_mhz: Option<u32>,
    pub mem_clock_mhz: Option<u32>,
    pub fan_pct: Option<u32>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ProcessRow {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f32,
    pub mem_mb: f64,
}

#[derive(Clone, Debug)]
pub struct DiskRow {
    pub name: String,
    pub mount: String,
    pub total_gb: f64,
    pub used_gb: f64,
    pub used_pct: f32,
    pub fs: String,
}

#[derive(Clone, Debug)]
pub struct NetRow {
    pub name: String,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub rx_total: u64,
    pub tx_total: u64,
}

#[derive(Clone, Debug)]
pub struct TempRow {
    pub label: String,
    pub celsius: f32,
}

pub struct MetricsEngine {
    sys: System,
    disks: Disks,
    networks: Networks,
    components: Components,
    nvml: Option<nvml_wrapper::Nvml>,
    last_net: Vec<(String, u64, u64)>,
    last_net_at: Instant,
    pub hist_cpu: Ring,
    pub hist_gpu: Ring,
    pub hist_ram: Ring,
    pub hist_gpu_temp: Ring,
    cores: usize,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub at: DateTime<Local>,
    pub host: String,
    pub os: String,
    pub uptime_s: u64,
    pub cpu_brand: String,
    pub cpu_usage: f32,
    pub cpu_per_core: Vec<f32>,
    pub cpu_freq_mhz: u64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_pct: f32,
    pub swap_used_gb: f64,
    pub swap_total_gb: f64,
    pub gpu: GpuSnapshot,
    pub disks: Vec<DiskRow>,
    pub nets: Vec<NetRow>,
    pub temps: Vec<TempRow>,
    pub top_cpu: Vec<ProcessRow>,
    pub top_mem: Vec<ProcessRow>,
    pub process_count: usize,
}

/// Bytes por segundo entre dos lecturas. El tiempo se mide: tras una pausa o con el equipo cargado
/// pasa más de un segundo, y dividir por uno mostraba una velocidad que nunca hubo.
fn rate(now: u64, before: u64, elapsed: Duration) -> f64 {
    let secs = elapsed.as_secs_f64();
    if secs > 0.0 {
        now.saturating_sub(before) as f64 / secs
    } else {
        0.0
    }
}

impl MetricsEngine {
    pub fn new() -> Self {
        let refresh = RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::everything())
            .with_memory(MemoryRefreshKind::everything());
        let mut sys = System::new_with_specifics(refresh);
        sys.refresh_all();

        let nvml = match nvml_wrapper::Nvml::init() {
            Ok(n) => Some(n),
            Err(e) => {
                eprintln!("NVML init failed (GPU metrics disabled): {e}");
                None
            }
        };

        Self {
            sys,
            disks: Disks::new_with_refreshed_list(),
            networks: Networks::new_with_refreshed_list(),
            components: Components::new_with_refreshed_list(),
            nvml,
            last_net: Vec::new(),
            last_net_at: Instant::now(),
            hist_cpu: Ring::new(HIST),
            hist_gpu: Ring::new(HIST),
            hist_ram: Ring::new(HIST),
            hist_gpu_temp: Ring::new(HIST),
            cores: System::physical_core_count().unwrap_or(1),
        }
    }

    pub fn physical_cores(&self) -> usize {
        self.cores
    }

    pub fn tick(&mut self) -> Snapshot {
        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        self.sys.refresh_processes(ProcessesToUpdate::All, true);
        self.disks.refresh(true);
        self.networks.refresh(true);
        self.components.refresh(true);

        // Brief sleep-like settle: sysinfo CPU % needs two samples.
        // We rely on previous refresh interval (~1s) from the UI loop.

        let cpus = self.sys.cpus();
        let cpu_usage = self.sys.global_cpu_usage();
        let cpu_per_core: Vec<f32> = cpus.iter().map(|c| c.cpu_usage()).collect();
        let cpu_brand = cpus
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_else(|| "CPU".into());
        let cpu_freq_mhz = cpus.first().map(|c| c.frequency()).unwrap_or(0);

        let ram_total = self.sys.total_memory() as f64;
        let ram_used = self.sys.used_memory() as f64;
        let ram_total_gb = ram_total / 1_073_741_824.0;
        let ram_used_gb = ram_used / 1_073_741_824.0;
        let ram_pct = if ram_total > 0.0 {
            (ram_used / ram_total * 100.0) as f32
        } else {
            0.0
        };
        let swap_total_gb = self.sys.total_swap() as f64 / 1_073_741_824.0;
        let swap_used_gb = self.sys.used_swap() as f64 / 1_073_741_824.0;

        let gpu = self.read_gpu();

        let disks: Vec<DiskRow> = self
            .disks
            .iter()
            .map(|d| {
                let total = d.total_space() as f64;
                let avail = d.available_space() as f64;
                let used = (total - avail).max(0.0);
                let used_pct = if total > 0.0 {
                    (used / total * 100.0) as f32
                } else {
                    0.0
                };
                DiskRow {
                    name: d.name().to_string_lossy().to_string(),
                    mount: d.mount_point().to_string_lossy().to_string(),
                    total_gb: total / 1_073_741_824.0,
                    used_gb: used / 1_073_741_824.0,
                    used_pct,
                    fs: d.file_system().to_string_lossy().to_string(),
                }
            })
            .collect();

        let elapsed = self.last_net_at.elapsed();
        self.last_net_at = Instant::now();
        let mut nets = Vec::new();
        for (name, data) in self.networks.iter() {
            let rx = data.total_received();
            let tx = data.total_transmitted();
            let (rx_bps, tx_bps) = if let Some((_, prx, ptx)) =
                self.last_net.iter().find(|(n, _, _)| n == name)
            {
                (rate(rx, *prx, elapsed), rate(tx, *ptx, elapsed))
            } else {
                (0.0, 0.0)
            };
            // Skip pure virtual noise if zero forever — still show active ones later.
            nets.push(NetRow {
                name: name.clone(),
                rx_bps,
                tx_bps,
                rx_total: rx,
                tx_total: tx,
            });
        }
        self.last_net = self
            .networks
            .iter()
            .map(|(n, d)| (n.clone(), d.total_received(), d.total_transmitted()))
            .collect();
        // Prefer interfaces with traffic or known names
        nets.sort_by(|a, b| {
            (b.rx_bps + b.tx_bps)
                .partial_cmp(&(a.rx_bps + a.tx_bps))
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut temps: Vec<TempRow> = self
            .components
            .iter()
            .filter_map(|c| {
                let t = c.temperature()?;
                // Filter absurd values
                if t.is_finite() && (0.0..=120.0).contains(&t) {
                    Some(TempRow {
                        label: c.label().to_string(),
                        celsius: t,
                    })
                } else {
                    None
                }
            })
            .collect();
        if let Some(gt) = gpu.temp_c {
            if !temps.iter().any(|t| t.label.to_lowercase().contains("gpu")) {
                temps.insert(
                    0,
                    TempRow {
                        label: format!("GPU {}", gpu.name),
                        celsius: gt,
                    },
                );
            }
        }

        let n_cpus = self.sys.cpus().len().max(1) as f32;
        let mut procs: Vec<ProcessRow> = self
            .sys
            .processes()
            .iter()
            .map(|(pid, p)| ProcessRow {
                pid: pid.as_u32(),
                name: p.name().to_string_lossy().to_string(),
                // sysinfo returns % of one core; normalize to overall % of all cores
                cpu_pct: p.cpu_usage() / n_cpus,
                mem_mb: p.memory() as f64 / 1_048_576.0,
            })
            .collect();

        let process_count = procs.len();
        let mut top_cpu = procs.clone();
        top_cpu.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        top_cpu.truncate(10);

        procs.sort_by(|a, b| {
            b.mem_mb
                .partial_cmp(&a.mem_mb)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let top_mem = procs.into_iter().take(10).collect();

        self.hist_cpu.push(cpu_usage);
        self.hist_ram.push(ram_pct);
        // Sin dato no hay punto: un cero se leería como GPU en reposo.
        if let Some(u) = gpu.util_pct {
            self.hist_gpu.push(u);
        }
        if let Some(t) = gpu.temp_c {
            self.hist_gpu_temp.push(t);
        }

        Snapshot {
            at: Local::now(),
            host: System::host_name().unwrap_or_else(|| "localhost".into()),
            os: System::long_os_version().unwrap_or_else(|| "Windows".into()),
            uptime_s: System::uptime(),
            cpu_brand,
            cpu_usage,
            cpu_per_core,
            cpu_freq_mhz,
            ram_used_gb,
            ram_total_gb,
            ram_pct,
            swap_used_gb,
            swap_total_gb,
            gpu,
            disks,
            nets,
            temps,
            top_cpu,
            top_mem,
            process_count,
        }
    }

    fn read_gpu(&self) -> GpuSnapshot {
        let Some(nvml) = &self.nvml else {
            return GpuSnapshot {
                error: Some("NVML no disponible (¿driver NVIDIA?)".into()),
                ..Default::default()
            };
        };

        let device = match nvml.device_by_index(0) {
            Ok(d) => d,
            Err(e) => {
                return GpuSnapshot {
                    error: Some(format!("GPU index 0: {e}")),
                    ..Default::default()
                };
            }
        };

        let name = device.name().unwrap_or_else(|_| "NVIDIA GPU".into());
        let util_pct = device
            .utilization_rates()
            .ok()
            .map(|u| u.gpu as f32);
        let (mem_used_mb, mem_total_mb) = device
            .memory_info()
            .ok()
            .map(|m| {
                (
                    Some(m.used as f64 / 1_048_576.0),
                    Some(m.total as f64 / 1_048_576.0),
                )
            })
            .unwrap_or((None, None));
        let temp_c = device
            .temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu)
            .ok()
            .map(|t| t as f32);
        let power_w = device
            .power_usage()
            .ok()
            .map(|mw| mw as f32 / 1000.0);
        let core_clock_mhz = device
            .clock_info(nvml_wrapper::enum_wrappers::device::Clock::Graphics)
            .ok();
        let mem_clock_mhz = device
            .clock_info(nvml_wrapper::enum_wrappers::device::Clock::Memory)
            .ok();
        let fan_pct = device.fan_speed(0).ok();

        GpuSnapshot {
            name,
            util_pct,
            mem_used_mb,
            mem_total_mb,
            temp_c,
            power_w,
            core_clock_mhz,
            mem_clock_mhz,
            fan_pct,
            error: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_does_not_turn_into_a_burst_of_traffic() {
        assert_eq!(rate(61_000, 1_000, Duration::from_secs(60)), 1_000.0);
        assert_eq!(rate(2_000, 1_000, Duration::from_secs(1)), 1_000.0);
        assert_eq!(rate(5, 9, Duration::from_secs(1)), 0.0);
    }
}
