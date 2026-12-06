//! Background update checking, streaming download with SHA-512 verification, and one-click
//! install & relaunch. Shares GitHub Release manifests (`latest*.yml` / `beta*.yml`) with
//! Electron 0.4.1 and honors `settings.general.beta_updates`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{Context, Entity, EventEmitter, Subscription, Task};
use playhead_core::updater::{self, UpdateCheck, UpdateInfo};
use playhead_model::actions::Tone;

use super::library::LibraryStore;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    Downloading {
        version: String,
        progress: u8,
    },
    Ready {
        info: UpdateInfo,
        /// Present when the downloaded artifact is verified and can self-install; `None` opens
        /// the GitHub release page (e.g. `.deb` or unbundled dev builds).
        file: Option<PathBuf>,
    },
    Error(String),
}

pub enum UpdaterEvent {
    Toast { text: String, tone: Tone },
}

pub struct UpdaterStore {
    library: Entity<LibraryStore>,
    status: UpdateStatus,
    last_beta_opt_in: bool,
    _task: Option<Task<()>>,
    _startup_task: Option<Task<()>>,
    _lib_sub: Subscription,
}

impl EventEmitter<UpdaterEvent> for UpdaterStore {}

impl UpdaterStore {
    pub fn new(library: Entity<LibraryStore>, cx: &mut Context<Self>) -> Self {
        let beta_opt_in = library.read(cx).shell().settings.general.beta_updates;
        let lib_sub = cx.observe(&library, |this, library, cx| {
            let now_beta = library.read(cx).shell().settings.general.beta_updates;
            if now_beta != this.last_beta_opt_in {
                this.last_beta_opt_in = now_beta;
                if now_beta {
                    this.check_now(false, cx);
                }
            }
        });
        let startup = updater::can_self_install().then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2500))
                    .await;
                let _ = this.update(cx, |this, cx| this.check_now(false, cx));
            })
        });
        Self {
            library,
            status: UpdateStatus::Idle,
            last_beta_opt_in: beta_opt_in,
            _task: None,
            _startup_task: startup,
            _lib_sub: lib_sub,
        }
    }

    pub fn status(&self) -> &UpdateStatus {
        &self.status
    }

    pub fn check_now(&mut self, manual: bool, cx: &mut Context<Self>) {
        if matches!(
            self.status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            return;
        }
        self.status = UpdateStatus::Checking;
        if manual {
            cx.emit(UpdaterEvent::Toast {
                text: "Checking for updates…".into(),
                tone: Tone::Info,
            });
        }
        cx.notify();

        let include_beta = self.library.read(cx).shell().settings.general.beta_updates;
        let task = cx
            .background_executor()
            .spawn(async move { updater::check_for_update(CURRENT_VERSION, include_beta) });
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(UpdateCheck::UpToDate) => {
                    this.status = UpdateStatus::Idle;
                    crate::telemetry::track(
                        &this.library,
                        "update_checked",
                        crate::telemetry::props([("available", serde_json::Value::Bool(false))]),
                        cx,
                    );
                    if manual {
                        cx.emit(UpdaterEvent::Toast {
                            text: format!("You're up to date (Playhead v{CURRENT_VERSION})."),
                            tone: Tone::Success,
                        });
                    }
                    cx.notify();
                }
                Ok(UpdateCheck::Available(info)) => {
                    crate::telemetry::track(
                        &this.library,
                        "update_checked",
                        crate::telemetry::props([("available", serde_json::Value::Bool(true))]),
                        cx,
                    );
                    if updater::can_self_install() {
                        this.start_download(info, manual, cx);
                    } else {
                        let ver = info.version.clone();
                        this.status = UpdateStatus::Ready { info, file: None };
                        if manual {
                            cx.emit(UpdaterEvent::Toast {
                                text: format!("Playhead v{ver} is available — click Update to download."),
                                tone: Tone::Success,
                            });
                        }
                        cx.notify();
                    }
                }
                Err(error) => {
                    let msg = error.to_string();
                    this.status = if manual {
                        UpdateStatus::Error(msg.clone())
                    } else {
                        UpdateStatus::Idle
                    };
                    if manual {
                        cx.emit(UpdaterEvent::Toast {
                            text: format!("Could not check for updates: {msg}"),
                            tone: Tone::Error,
                        });
                    }
                    cx.notify();
                }
            });
        }));
    }

    fn start_download(&mut self, info: UpdateInfo, manual: bool, cx: &mut Context<Self>) {
        let version = info.version.clone();
        self.status = UpdateStatus::Downloading {
            version: version.clone(),
            progress: 0,
        };
        cx.notify();

        let dest_dir = self.library.read(cx).paths().root.join("updates");
        let pct = Arc::new(AtomicU8::new(0));
        let pct_bg = pct.clone();
        let info_bg = info.clone();
        let dl_task = cx.background_executor().spawn(async move {
            updater::download_update(&info_bg, &dest_dir, |done, total| {
                if let Some(total) = total.filter(|&t| t > 0) {
                    let p = ((done.saturating_mul(100)) / total).min(100) as u8;
                    pct_bg.store(p, Ordering::Relaxed);
                }
            })
        });

        // Poll progress lightly while downloading so the UI updates smoothly.
        let version_poll = version.clone();
        let pct_poll = pct.clone();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let keep_going = this
                .update(cx, |this, cx| {
                    if let UpdateStatus::Downloading { version, progress } = &mut this.status {
                        if *version == version_poll {
                            let next = pct_poll.load(Ordering::Relaxed);
                            if *progress != next {
                                *progress = next;
                                cx.notify();
                            }
                            return true;
                        }
                    }
                    false
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();

        self._task = Some(cx.spawn(async move |this, cx| {
            let result = dl_task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(file) => {
                    let ver = info.version.clone();
                    this.status = UpdateStatus::Ready {
                        info,
                        file: Some(file),
                    };
                    if manual {
                        cx.emit(UpdaterEvent::Toast {
                            text: format!("Playhead v{ver} is ready to install."),
                            tone: Tone::Success,
                        });
                    }
                    cx.notify();
                }
                Err(error) => {
                    let msg = error.to_string();
                    this.status = UpdateStatus::Error(msg.clone());
                    if manual {
                        cx.emit(UpdaterEvent::Toast {
                            text: format!("Update download failed: {msg}"),
                            tone: Tone::Error,
                        });
                    }
                    cx.notify();
                }
            });
        }));
    }

    /// Installs a verified update and quits (spawning the relauncher), or opens the release page.
    pub fn install_or_open(&mut self, cx: &mut Context<Self>) {
        let UpdateStatus::Ready { info, file } = self.status.clone() else {
            return;
        };
        crate::telemetry::track(
            &self.library,
            "app_update_install_clicked",
            crate::telemetry::props([
                ("version", serde_json::Value::String(info.version.clone())),
                ("prerelease", serde_json::Value::Bool(info.is_prerelease)),
                ("self_install", serde_json::Value::Bool(file.is_some())),
            ]),
            cx,
        );
        let Some(path) = file else {
            cx.open_url(&info.release_url);
            return;
        };
        match updater::install_and_relaunch(&path) {
            Ok(()) => cx.quit(),
            Err(error) => {
                let msg = format!("Could not install update: {error}");
                self.status = UpdateStatus::Error(msg.clone());
                cx.emit(UpdaterEvent::Toast {
                    text: msg,
                    tone: Tone::Error,
                });
                cx.notify();
            }
        }
    }
}
