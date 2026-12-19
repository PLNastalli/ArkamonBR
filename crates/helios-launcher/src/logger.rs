use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};

use helios_core::paths;

struct HeliosLogger {
    file: Mutex<Option<File>>,
}

static BUFFER: OnceLock<Mutex<Option<Arc<Mutex<Vec<String>>>>>> = OnceLock::new();

pub fn set_buffer(buf: Arc<Mutex<Vec<String>>>) {
    let slot = BUFFER.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = slot.lock() {
        *g = Some(buf);
    }
}

impl Log for HeliosLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "[{}] {:<5} {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            record.level(),
            record.args()
        );
        eprintln!("{}", line);
        if let Ok(mut g) = self.file.lock() {
            if let Some(f) = g.as_mut() {
                let _ = writeln!(f, "{}", line);
                let _ = f.flush();
            }
        }
        if let Some(slot) = BUFFER.get() {
            if let Ok(g) = slot.lock() {
                if let Some(buf) = g.as_ref() {
                    if let Ok(mut b) = buf.lock() {
                        b.push(line);
                        if b.len() > 2500 {
                            let drain = b.len() - 2000;
                            b.drain(0..drain);
                        }
                    }
                }
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut g) = self.file.lock() {
            if let Some(f) = g.as_mut() {
                let _ = f.flush();
            }
        }
    }
}

pub fn init() {
    let dir = paths::launcher_directory();
    let _ = std::fs::create_dir_all(&dir);
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("launcher.log"))
        .ok();
    let logger = HeliosLogger {
        file: Mutex::new(file),
    };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }
}