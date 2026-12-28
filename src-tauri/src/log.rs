//! What went wrong, in a file in the data folder. The diagnostics page shows the end of it. It
//! stays on this PC.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use tracing::Level;
use tracing_subscriber::fmt::MakeWriter;

/// A repeated problem must not fill the disk: at this size the file becomes the old one.
const LARGEST: u64 = 256 * 1024;

fn file_in(data: &Path) -> PathBuf {
    data.join("logs").join("wtfsonos.log")
}

/// Keeps every warning of this process from now on.
pub fn to_file(data: &Path) {
    let log = Log(Mutex::new(Current { path: file_in(data), open: None }));
    install(tracing_subscriber::fmt().with_ansi(false).with_writer(log));
}

/// For the modes without a window: whoever started the program reads its standard error.
pub fn to_stderr() {
    install(tracing_subscriber::fmt().with_ansi(false).with_writer(io::stderr));
}

fn install<W>(
    builder: tracing_subscriber::fmt::SubscriberBuilder<
        tracing_subscriber::fmt::format::DefaultFields,
        tracing_subscriber::fmt::format::Format,
        tracing_subscriber::filter::LevelFilter,
        W,
    >,
) where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    let subscriber = builder.with_max_level(Level::WARN).finish();
    // Fails only when there is one already.
    let _ = tracing::subscriber::set_global_default(subscriber);
}

/// The newest lines, oldest first.
pub fn newest(data: &Path, count: usize) -> Vec<String> {
    let path = file_in(data);
    let read = |path: &Path| fs::read(path).unwrap_or_default();
    let text = [read(&path.with_extension("old")), read(&path)].concat();
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<_> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].iter().map(|line| (*line).to_owned()).collect()
}

struct Log(Mutex<Current>);

struct Current {
    path: PathBuf,
    /// Opened with the first line, so that a start without problems writes nothing.
    open: Option<(File, u64)>,
}

impl<'a> MakeWriter<'a> for Log {
    type Writer = Line<'a>;

    fn make_writer(&'a self) -> Line<'a> {
        Line(self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

struct Line<'a>(MutexGuard<'a, Current>);

impl Write for Line<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Current {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.open.as_ref().is_some_and(|(_, size)| *size >= LARGEST) {
            self.open = None;
            fs::rename(&self.path, self.path.with_extension("old"))?;
        }
        let (file, size) = match &mut self.open {
            Some(open) => open,
            None => {
                if let Some(folder) = self.path.parent() {
                    fs::create_dir_all(folder)?;
                }
                let file = File::options().create(true).append(true).open(&self.path)?;
                let size = file.metadata()?.len();
                self.open.insert((file, size))
            }
        };
        let written = file.write(bytes)?;
        *size += written as u64;
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_are_kept_and_the_file_stays_small() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(newest(folder.path(), 5), Vec::<String>::new());
        let log = Log(Mutex::new(Current { path: file_in(folder.path()), open: None }));
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(Level::WARN)
            .with_writer(log)
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!("not worth keeping");
            for n in 0..6_000 {
                tracing::warn!("the speaker did not answer, {n} {}", "x".repeat(100));
            }
        });
        let lines = newest(folder.path(), 3);
        assert!(lines.len() == 3 && lines[2].contains("answer, 5999 "), "{lines:?}");
        assert!(lines.iter().all(|line| line.contains("WARN")));
        let sizes: Vec<u64> = fs::read_dir(folder.path().join("logs"))
            .unwrap()
            .map(|file| file.unwrap().metadata().unwrap().len())
            .collect();
        assert_eq!(sizes.len(), 2);
        assert!(sizes.iter().all(|size| *size < LARGEST + 1_000), "{sizes:?}");
    }
}
