use sysinfo::{ProcessesToUpdate, System};

#[derive(Debug, Clone)]
pub struct ProcessMemory {
    pub pid: u32,
    pub name: String,
    pub start_time: u64,
    pub memory_mb: f64,
}

#[derive(Debug)]
pub struct MemorySnapshot {
    pub total_mb: f64,
    pub used_mb: f64,
    pub usage_percent: f32,
    pub top_processes: Vec<ProcessMemory>,
}

pub struct Monitor {
    system: System,
}

impl Monitor {
    pub fn new() -> Self {
        Self {
            system: System::new(),
        }
    }

    pub fn snapshot(&mut self) -> MemorySnapshot {
        self.system.refresh_memory();
        self.system.refresh_processes(ProcessesToUpdate::All, true);

        let total_mb = bytes_to_mb(self.system.total_memory());
        let used_mb = bytes_to_mb(self.system.used_memory());
        let usage_percent = if total_mb > 0.0 {
            (used_mb / total_mb * 100.0) as f32
        } else {
            0.0
        };

        let mut processes: Vec<ProcessMemory> = self
            .system
            .processes()
            .iter()
            .map(|(pid, process)| ProcessMemory {
                pid: pid.as_u32(),
                name: process.name().to_string_lossy().into_owned(),
                start_time: process.start_time(),
                memory_mb: bytes_to_mb(process.memory()),
            })
            .collect();

        processes.sort_by(|a, b| {
            b.memory_mb
                .partial_cmp(&a.memory_mb)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        processes.truncate(5);

        MemorySnapshot {
            total_mb,
            used_mb,
            usage_percent,
            top_processes: processes,
        }
    }
}

fn bytes_to_mb(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}
