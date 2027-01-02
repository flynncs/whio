use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::Arc,
    time::Duration,
};

use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    sync::watch,
    time::Instant,
};
use uuid::Uuid;

use crate::acquisition::ports::{
    AcquisitionTarget, ImportError, ImportJob, ImportOutcome, ImportedItem,
};

const LIST_FORMAT: &str = "$mb_albumid $mb_trackid $path";

pub mod config {
    use std::{path::PathBuf, time::Duration};

    use crate::integrations::document_http::enabled_flag;
    use crate::platform::config::{ConfigError, Vars, invalid, parse_timeout};

    #[derive(Debug, Clone)]
    pub struct Config {
        pub command: String,
        pub config: PathBuf,
        pub deadline: Duration,
        pub stall: Duration,
    }

    pub(crate) fn from_vars(vars: &Vars) -> Result<Option<Config>, ConfigError> {
        if !enabled_flag(vars, "WHIO_ACQUISITION_ENABLED")? {
            return Ok(None);
        }
        let command = vars
            .get("WHIO_BEETS_COMMAND")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("beet")
            .to_owned();
        let config = PathBuf::from(
            vars.get("WHIO_BEETS_CONFIG")
                .map(String::as_str)
                .unwrap_or("/etc/whio/beets.yaml"),
        );
        let bounded = |name: &'static str, def: u64, min: u64, max: u64| {
            let v = parse_timeout(vars, name, def)?;
            if !(min..=max).contains(&v.as_secs()) {
                return Err(invalid(
                    name,
                    &v.as_secs().to_string(),
                    "must be within the allowed range",
                ));
            }
            Ok(v)
        };
        Ok(Some(Config {
            command,
            config,
            deadline: bounded("WHIO_BEETS_DEADLINE_SECONDS", 600, 30, 7200)?,
            stall: bounded("WHIO_BEETS_STALL_SECONDS", 120, 5, 3600)?,
        }))
    }
}

pub struct Beets {
    command: String,
    config: PathBuf,
    library_dir: PathBuf,
    deadline: Duration,
    stall: Duration,
    work_root: PathBuf,
}

impl Beets {
    pub fn new(config: &config::Config, library_dir: PathBuf) -> Self {
        Self {
            command: config.command.clone(),
            config: config.config.clone(),
            library_dir,
            deadline: config.deadline,
            stall: config.stall,
            work_root: std::env::temp_dir(),
        }
    }

    #[tracing::instrument(skip_all, fields(backend = "beets", kind = job.target.kind()))]
    pub async fn import(&self, job: &ImportJob) -> Result<ImportOutcome, ImportError> {
        let scratch = TempDir(
            self.work_root
                .join(format!("whio-beets-{}", Uuid::now_v7())),
        );
        let path = scratch.0.clone();
        tokio::task::spawn_blocking(move || std::fs::create_dir_all(path))
            .await
            .map_err(|_| ImportError::Failed { status: None })?
            .map_err(|_| ImportError::Failed { status: None })?;

        let library = scratch.0.join("library.db");
        let deadline = Instant::now() + self.deadline;

        let mut args = self.common_args(&library);
        args.extend(["import", "-q"].map(OsString::from));
        if matches!(job.target, AcquisitionTarget::Recording(_)) {
            args.push(OsString::from("-s"));
        }
        args.extend([
            OsString::from("--search-id"),
            OsString::from(job.target.id().to_string()),
            job.path.clone().into_os_string(),
        ]);
        let (status, _) = self.run(&args, false, deadline).await?;
        if !status.success() {
            return Err(ImportError::Failed {
                status: status.code(),
            });
        }

        let mut listing = self.common_args(&library);
        listing.extend(["ls", "-f", LIST_FORMAT].map(OsString::from));
        let (status, output) = self.run(&listing, true, deadline).await?;
        if !status.success() {
            return Err(ImportError::Failed {
                status: status.code(),
            });
        }
        Ok(ImportOutcome {
            items: output
                .as_deref()
                .unwrap_or_default()
                .lines()
                .filter_map(parse_item)
                .collect(),
        })
    }

    fn common_args(&self, library: &Path) -> Vec<OsString> {
        vec![
            OsString::from("-c"),
            self.config.clone().into_os_string(),
            OsString::from("-l"),
            library.to_path_buf().into_os_string(),
            OsString::from("-d"),
            self.library_dir.clone().into_os_string(),
            OsString::from("-v"),
        ]
    }

    async fn run(
        &self,
        args: &[OsString],
        capture: bool,
        deadline: Instant,
    ) -> Result<(ExitStatus, Option<String>), ImportError> {
        let mut cmd = Command::new(&self.command);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ImportError::Unavailable
            } else {
                ImportError::Failed { status: None }
            }
        })?;
        let group = ProcessGroup::of(&child);
        let (tx, mut activity) = watch::channel(Instant::now());
        let collected = capture.then(|| Arc::new(parking_lot::Mutex::new(Vec::<u8>::new())));
        let mut readers = tokio::task::JoinSet::new();
        if let Some(out) = child.stdout.take() {
            readers.spawn(read_stream(out, collected.clone(), tx.clone()));
        }
        if let Some(err) = child.stderr.take() {
            readers.spawn(read_stream(err, None, tx));
        }

        let outcome = loop {
            let stall_at = *activity.borrow() + self.stall;
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(deadline) => {
                    group.kill();
                    let _ = child.wait().await;
                    break Err(ImportError::TimedOut);
                }
                _ = tokio::time::sleep_until(stall_at) => {
                    if Instant::now().saturating_duration_since(*activity.borrow()) < self.stall {
                        continue;
                    }
                    group.kill();
                    let _ = child.wait().await;
                    break Err(ImportError::Stalled);
                }
                status = child.wait() => break status.map_err(|_| ImportError::Failed { status: None }),
                _ = activity.changed() => continue,
            }
        };
        group.kill();

        let drained = tokio::time::timeout_at(deadline, async {
            while let Some(res) = readers.join_next().await {
                match res {
                    Ok(Ok(())) => {}
                    _ => return Err(ImportError::Failed { status: None }),
                }
            }
            Ok(())
        })
        .await
        .unwrap_or(Err(ImportError::TimedOut));
        if drained.is_err() {
            readers.abort_all();
        }
        let status = match (outcome, drained) {
            (Err(e @ ImportError::Failed { .. }), _) => return Err(e),
            (_, Err(e)) => return Err(e),
            (res, Ok(())) => res?,
        };
        let output = collected.map(|c| String::from_utf8_lossy(&c.lock()).into_owned());
        Ok((status, output))
    }
}

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn read_stream<R: AsyncRead + Unpin>(
    mut stream: R,
    collected: Option<Arc<parking_lot::Mutex<Vec<u8>>>>,
    activity: watch::Sender<Instant>,
) -> std::io::Result<()> {
    let mut buf = [0u8; 8192];
    loop {
        match stream.read(&mut buf).await {
            Ok(0) => return Ok(()),
            Ok(n) => {
                if let Some(c) = &collected {
                    c.lock().extend_from_slice(&buf[..n]);
                }
                let _ = activity.send_replace(Instant::now());
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

struct ProcessGroup {
    #[cfg(unix)]
    pid: i32,
}

impl ProcessGroup {
    fn of(child: &Child) -> Self {
        #[cfg(unix)]
        {
            Self {
                pid: child.id().map(|p| p as i32).unwrap_or(0),
            }
        }
        #[cfg(not(unix))]
        {
            let _ = child;
            Self {}
        }
    }

    fn kill(&self) {
        #[cfg(unix)]
        if self.pid != 0 {
            unsafe {
                libc::killpg(self.pid, libc::SIGKILL);
            }
        }
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        self.kill();
    }
}

fn parse_item(line: &str) -> Option<ImportedItem> {
    let mut parts = line.splitn(3, ' ');
    let release = parts.next().unwrap_or_default();
    let recording = parts.next().unwrap_or_default();
    let path = parts.next().unwrap_or_default();
    (!path.is_empty()).then(|| ImportedItem {
        release_id: (!release.is_empty()).then(|| release.to_owned()),
        recording_id: (!recording.is_empty()).then(|| recording.to_owned()),
        path: PathBuf::from(path),
    })
}
