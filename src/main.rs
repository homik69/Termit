mod stats;
mod terminal;
mod ui;

use stats::{Process, SortMode};
use std::collections::HashMap;
use std::io::Write;
use std::time::{Duration, Instant};
use terminal::{Key, RawTermit};
use ui::Rect;

const TICK_RATE: Duration = Duration::from_secs(1);
const HISTORY_LEN: usize = 120;
const GPU_NAME_NOISE: [&str; 7] = [
    "Advanced Micro Devices, Inc. [AMD/ATI]",
    "Corporation",
    "rev c0",
    "Navi 48",
    "[",
    "]",
    "()",
];

struct Monitor {
    prev_ticks: (u64, u64),
    cpu_percent: usize,
    cpu_history: Vec<usize>,
    used_ram: u32,
    total_ram: u32,
    termit_ram: f64,
    processes: Vec<Process>,
    prev_proc_times: HashMap<u32, (u64, u64)>,
    last_refresh: Instant,
}

impl Monitor {
    fn new() -> Self {
        Monitor {
            prev_ticks: stats::get_cpu_ticks(),
            cpu_percent: 0,
            cpu_history: Vec::new(),
            used_ram: 0,
            total_ram: 0,
            termit_ram: 0.0,
            processes: Vec::new(),
            prev_proc_times: HashMap::new(),
            last_refresh: Instant::now(),
        }
    }

    fn refresh(&mut self, sort_mode: SortMode) {
        let (idle, total) = stats::get_cpu_ticks();
        let total_diff = total.saturating_sub(self.prev_ticks.1);
        let idle_diff = idle.saturating_sub(self.prev_ticks.0);
        if total_diff > 0 {
            self.cpu_percent = (total_diff.saturating_sub(idle_diff) * 100 / total_diff) as usize;
        }
        self.prev_ticks = (idle, total);

        self.cpu_history.push(self.cpu_percent);
        if self.cpu_history.len() > HISTORY_LEN {
            self.cpu_history.remove(0);
        }

        (self.used_ram, self.total_ram) = stats::get_ram_info();
        self.termit_ram = stats::get_app_ram_mb();
        let now = Instant::now();
        let elapsed_ns = now.duration_since(self.last_refresh).as_nanos().max(1) as f64;
        let percent = |curr: u64, prev: u64| (curr.saturating_sub(prev) as f64 * 100.0 / elapsed_ns) as f32;

        self.processes = stats::list_processes();
        for p in &mut self.processes {
            if let Some(&(cpu, gpu)) = self.prev_proc_times.get(&p.pid) {
                p.cpu_percent = percent(p.cpu_time_ns, cpu);
                p.gpu_percent = percent(p.gpu_time_ns, gpu);
            }
        }
        self.prev_proc_times = self.processes.iter().map(|p| (p.pid, (p.cpu_time_ns, p.gpu_time_ns))).collect();
        self.last_refresh = now;
        stats::sort_processes(&mut self.processes, sort_mode);
    }

    fn ram_percent(&self) -> usize {
        if self.total_ram > 0 { (self.used_ram as usize * 100) / self.total_ram as usize } else { 0 }
    }
}

fn clean_gpu_name(name: &str) -> String {
    GPU_NAME_NOISE
        .iter()
        .fold(name.to_string(), |s, noise| s.replace(noise, ""))
        .trim()
        .to_string()
}

struct View {
    sort_mode: SortMode,
    per_core: bool,
    cpu_count: usize,
    scroll: usize,
}

impl View {
    fn cpu_scale_label(&self) -> &'static str {
        if self.per_core { "Per core" } else { "Total" }
    }

    fn process_cpu(&self, p: &Process) -> f32 {
        if self.per_core { p.cpu_percent } else { p.cpu_percent / self.cpu_count as f32 }
    }
}

fn draw_system(m: &Monitor, view: &View, cpu_name: &str, gpu_name: &str, rect: Rect) {
    let bar_width = rect.width.saturating_sub(18).clamp(8, 20);
    let rows = [
        ("CPU Usage:", format!("{}%", m.cpu_percent)),
        ("CPU Bar:", ui::make_progress_bar(m.cpu_percent, bar_width)),
        ("RAM Usage:", format!("{} / {} MB", m.used_ram, m.total_ram)),
        ("RAM Bar:", ui::make_progress_bar(m.ram_percent(), bar_width)),
        ("Termit RAM:", format!("{:.2} MB", m.termit_ram)),
        ("CPU Model:", cpu_name.to_string()),
        ("GPU Model:", gpu_name.to_string()),
        ("Sort:", format!("{} [Tab]", view.sort_mode.label())),
        ("CPU Scale:", format!("{} [C]", view.cpu_scale_label())),
        ("Exit:", "Q / Ctrl+C".to_string()),
    ];
    ui::draw_panel("System & Memory", rect, rows);
}

fn draw_processes(processes: &[Process], view: &View, rect: Rect) {
    let scroll = view.scroll;
    let end = (scroll + rect.inner_height()).min(processes.len());
    let start = if processes.is_empty() { 0 } else { scroll + 1 };
    let title = format!("Processes ({}) [{start}-{end}/{}]", view.sort_mode.label(), processes.len());

    let rows = processes[scroll.min(end)..end].iter().map(|p| {
        let value = match view.sort_mode {
            SortMode::Ram => format!("{} MB (PID {})", p.ram_mb, p.pid),
            SortMode::Cpu => format!("{:.1}% (PID {})", view.process_cpu(p), p.pid),
            SortMode::Gpu => format!("{:.1}% (PID {})", p.gpu_percent, p.pid),
        };
        (format!("{}:", p.name), value)
    });
    ui::draw_panel(&title, rect, rows);
}

fn main() {
    let term = RawTermit::new().unwrap();
    let cpu_name = stats::get_cpu_name();
    let gpu_name = clean_gpu_name(&stats::get_gpu_name());

    let mut monitor = Monitor::new();
    let mut view = View { sort_mode: SortMode::Ram, per_core: true, cpu_count: stats::cpu_count(), scroll: 0 };
    let mut prev_size = (0, 0);
    let mut last_update = Instant::now() - TICK_RATE;

    loop {
        if last_update.elapsed() >= TICK_RATE {
            monitor.refresh(view.sort_mode);
            last_update = Instant::now();
        }

        let size = terminal::get_termit_size();
        if size != prev_size {
            print!("\x1b[2J");
            prev_size = size;
        }
        print!("\x1b[H");

        let screen = Rect { x: 1, y: 2, width: size.0, height: size.1.saturating_sub(2) };
        let (top, bottom) = screen.split_vertical(55);
        let (left, right) = top.split_horizontal(42);
        view.scroll = view.scroll.min(monitor.processes.len().saturating_sub(bottom.inner_height()));

        draw_system(&monitor, &view, &cpu_name, &gpu_name, left);
        ui::draw_btop_graph(&format!("CPU Graph [{}%]", monitor.cpu_percent), &monitor.cpu_history, right);
        draw_processes(&monitor.processes, &view, bottom);
        let _ = std::io::stdout().flush();

        let timeout = TICK_RATE.saturating_sub(last_update.elapsed()).as_millis().clamp(10, 1000) as i32;
        match term.read_key(timeout) {
            Some(Key::Quit) => break,
            Some(Key::Tab) => {
                view.sort_mode.toggle();
                stats::sort_processes(&mut monitor.processes, view.sort_mode);
            }
            Some(Key::CpuScale) => view.per_core = !view.per_core,
            Some(Key::Up) => view.scroll = view.scroll.saturating_sub(1),
            Some(Key::Down) => view.scroll += 1,
            None => {}
        }
    }
}
