use chrono::{Local, NaiveDate};
use log::{LevelFilter, Log, Metadata, Record};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::sync::Mutex;

struct Logger {
    file: Mutex<Option<(NaiveDate, File)>>,
}

static LOGGER: Logger = Logger {
    file: Mutex::new(None),
};

pub fn init() {
    if let Err(error) = log::set_logger(&LOGGER) {
        eprintln!("Cannot initialize logging: {error}");
        return;
    }
    log::set_max_level(LevelFilter::Info);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("Panic: {info}");
        previous(info);
    }));
}

impl Logger {
    fn append(&self, date: NaiveDate, line: &str) -> io::Result<()> {
        let mut current = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((day, file)) = current.as_mut() {
            if *day == date {
                return file.write_all(line.as_bytes());
            }
        }

        fs::create_dir_all("logs")?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(format!("logs/{date}.log"))?;
        file.write_all(line.as_bytes())?;
        *current = Some((date, file));
        Ok(())
    }
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let now = Local::now();
        let line = format!(
            "{} [{}] [{}] {}\n",
            now.format("%Y-%m-%d %H:%M:%S%.3f"),
            record.level(),
            record.target(),
            record.args()
        );
        let _ = io::stderr().write_all(line.as_bytes());
        if let Err(error) = self.append(now.date_naive(), &line) {
            let _ = writeln!(io::stderr(), "Cannot write log file: {error}");
        }
    }

    fn flush(&self) {
        let mut current = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, file)) = current.as_mut() {
            let _ = file.flush();
        }
    }
}
