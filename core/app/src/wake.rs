//! How a second Datardo started on a data folder wakes the one that holds it (`window.single-instance`), as Electron's
//! `second-instance` did: the first listens on a local socket of its own (a Unix socket in the data folder, a named
//! pipe on Windows), the second connects to it and quits, and the first starts `window.single-instance`, which shows
//! its window. Nothing is read from what connects: a connection is the whole message.

use std::io;
use std::path::Path;

/// Listens for the Datardos started after this one on the same data folder, calling `woken` for each, until Datardo
/// ends. Called once the folder is locked by this Datardo.
///
/// # Errors
/// The system's, when the socket cannot be made: the second Datardo then quits without waking this one.
pub fn listen(folder: &Path, woken: impl Fn() + Send + Sync + 'static) -> io::Result<()> {
    platform::listen(folder, Box::new(woken))
}

/// Wakes the Datardo that holds the data folder; false when none answered.
#[must_use]
pub fn wake(folder: &Path) -> bool {
    platform::wake(folder)
}

#[cfg(unix)]
mod platform {
    use std::io::{self, Write as _};
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use tokio::net::UnixListener;

    /// The socket, beside the lock in the data folder.
    const SOCKET: &str = "datardo.socket";

    fn socket(folder: &Path) -> PathBuf {
        folder.join(SOCKET)
    }

    pub(super) fn listen(folder: &Path, woken: Box<dyn Fn() + Send + Sync>) -> io::Result<()> {
        let path = socket(folder);
        // This Datardo holds the lock: a socket left there is one of a Datardo that ended without removing it.
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let listener = UnixListener::bind(&path)?;
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                drop(stream);
                woken();
            }
        });
        Ok(())
    }

    pub(super) fn wake(folder: &Path) -> bool {
        UnixStream::connect(socket(folder)).and_then(|mut stream| stream.write_all(b"\n")).is_ok()
    }
}

#[cfg(windows)]
mod platform {
    use std::io;
    use std::path::Path;
    use tokio::net::windows::named_pipe::ServerOptions;

    /// The pipe of a data folder: named after the folder, its case folded as Windows compares paths.
    fn pipe(folder: &Path) -> String {
        // FNV-1a: a short, stable name for any path.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in folder.to_string_lossy().to_lowercase().bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        format!(r"\\.\pipe\datardo-{hash:016x}")
    }

    pub(super) fn listen(folder: &Path, woken: Box<dyn Fn() + Send + Sync>) -> io::Result<()> {
        let name = pipe(folder);
        let mut server = ServerOptions::new().first_pipe_instance(true).create(&name)?;
        tokio::spawn(async move {
            loop {
                if server.connect().await.is_err() {
                    return;
                }
                let Ok(next) = ServerOptions::new().create(&name) else {
                    return;
                };
                drop(std::mem::replace(&mut server, next));
                woken();
            }
        });
        Ok(())
    }

    pub(super) fn wake(folder: &Path) -> bool {
        std::fs::OpenOptions::new().write(true).open(pipe(folder)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    mod the_wake {
        use super::*;

        #[tokio::test]
        async fn reaches_the_datardo_that_listens_on_the_folder_and_no_other() {
            let folder = tempfile::tempdir().unwrap();
            assert!(!wake(folder.path()));
            let woken = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&woken);
            listen(folder.path(), move || {
                counted.fetch_add(1, Ordering::SeqCst);
            })
            .unwrap();
            let path = folder.path().to_path_buf();
            assert!(tokio::task::spawn_blocking(move || wake(&path)).await.unwrap());
            for _ in 0..100 {
                if woken.load(Ordering::SeqCst) == 1 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert_eq!(woken.load(Ordering::SeqCst), 1);
        }
    }
}
