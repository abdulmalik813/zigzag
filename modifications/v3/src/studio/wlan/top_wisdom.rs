//! Top Wisdom Connect: find a Top Wisdom / RICOMA printer (EMB Link
//! protocol) on port 222, list its files, download them, and upload files
//! from this computer. Conflicts are never overwritten: the upload waits
//! for a new name from a warning dialog.

mod protocol;

use super::*;
use crate::dialog;
use crate::theme::{caption, pal_ui, semibold, space};
use eframe::egui;
use protocol::{NameIssue, PrinterStatus, RemoteFile};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

pub(crate) const NAME: &str = "Top Wisdom Connect";
const PORT: u16 = protocol::PORT;

#[derive(Clone)]
struct Found {
    host: String,
    status: PrinterStatus,
}

struct ScanState {
    total: usize,
    done: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
}

struct Downloading {
    name: String,
    bytes: u64,
    total: u64,
}

struct Uploading {
    name: String,
    sent: u64,
    total: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoticeKind {
    Success,
    Error,
    Info,
}

struct Notice {
    kind: NoticeKind,
    text: String,
}

impl Notice {
    fn success(text: impl Into<String>) -> Self {
        Self { kind: NoticeKind::Success, text: text.into() }
    }

    fn error(text: impl Into<String>) -> Self {
        Self { kind: NoticeKind::Error, text: text.into() }
    }

    fn info(text: impl Into<String>) -> Self {
        Self { kind: NoticeKind::Info, text: text.into() }
    }
}

enum ConflictKind {
    Exists,
    BadName(NameIssue),
}

struct Conflict {
    path: PathBuf,
    original: String,
    target: String,
    kind: ConflictKind,
    error: Option<String>,
    focus: bool,
}

enum Action {
    Download(RemoteFile),
    Upload,
}

enum Event {
    ScanDone { id: u64, found: Vec<protocol::Discovered> },
    Connected { host: String, status: PrinterStatus, files: Vec<RemoteFile> },
    ConnectFailed { host: String, error: String },
    FilesListed { host: String, status: PrinterStatus, files: Vec<RemoteFile> },
    FilesFailed { host: String, error: String },
    DownloadProgress { bytes: u64, total: u64 },
    Downloaded { name: String, dest: PathBuf },
    DownloadFailed { name: String, error: String },
    UploadProgress { sent: u64, total: u64 },
    Uploaded { target: String, status: PrinterStatus, files: Vec<RemoteFile> },
    UploadConflict { path: PathBuf, target: String, status: PrinterStatus, files: Vec<RemoteFile> },
    UploadFailed { target: String, error: String },
}

#[derive(Clone)]
struct Reporter {
    tx: Sender<Event>,
    ctx: Option<egui::Context>,
}

impl Reporter {
    fn send(&self, event: Event) {
        let _ = self.tx.send(event);
        if let Some(ctx) = &self.ctx {
            ctx.request_repaint();
        }
    }
}

/// Everything Top Wisdom Connect remembers while ZigZag is open: the last
/// printer found or typed, its files, and any transfer under way.
pub(crate) struct Panel {
    /// Port for printer connections; 222 in normal use (tests point it at a
    /// mock server on an ephemeral port).
    port: u16,
    address: String,
    found: Vec<Found>,
    selected: Option<String>,
    status: Option<PrinterStatus>,
    files: Vec<RemoteFile>,
    scanning: Option<ScanState>,
    scan_id: u64,
    scanned: bool,
    connecting: Option<String>,
    refreshing: bool,
    downloading: Option<Downloading>,
    upload: Option<Uploading>,
    queue: VecDeque<PathBuf>,
    conflict: Option<Conflict>,
    notice: Option<Notice>,
    download_target: Option<RemoteFile>,
    last_dir: Option<PathBuf>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    ctx: Option<egui::Context>,
}

impl Default for Panel {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            port: PORT,
            address: String::new(),
            found: Vec::new(),
            selected: None,
            status: None,
            files: Vec::new(),
            scanning: None,
            scan_id: 0,
            scanned: false,
            connecting: None,
            refreshing: false,
            downloading: None,
            upload: None,
            queue: VecDeque::new(),
            conflict: None,
            notice: None,
            download_target: None,
            last_dir: None,
            tx,
            rx,
            ctx: None,
        }
    }
}

fn status_line(status: &PrinterStatus, count: Option<usize>) -> String {
    let ready = if status.ready() {
        tr("Ready").to_string()
    } else {
        tr!("Printer status {code}", code = status.code)
    };
    let files = count.unwrap_or(status.file_count as usize);
    format!("{ready} · {}", tr!("{n} files", n = files))
}

fn issue_text(issue: NameIssue) -> &'static str {
    match issue {
        NameIssue::Empty => tr("Enter a file name."),
        NameIssue::Characters => {
            tr("Use only printable ASCII letters, numbers, and punctuation other than / and \\; do not start or end with a space.")
        }
        NameIssue::TooLong => {
            tr("The printer takes up to 8 characters before a 3-letter extension, or up to 14 characters with no extension.")
        }
    }
}

impl Panel {
    fn reporter(&self) -> Reporter {
        Reporter { tx: self.tx.clone(), ctx: self.ctx.clone() }
    }

    fn transfer_busy(&self) -> bool {
        self.upload.is_some()
            || !self.queue.is_empty()
            || self.conflict.is_some()
            || self.downloading.is_some()
    }

    /// Called when the Top Wisdom Connect page opens: start looking for a
    /// printer unless one is already selected.
    pub(in crate::wlan) fn on_open(&mut self, ctx: &egui::Context) {
        self.ctx = Some(ctx.clone());
        if self.transfer_busy() {
            return;
        }
        if self.selected.is_some() {
            if !self.refreshing && self.connecting.is_none() {
                self.refresh();
            }
        } else if self.scanning.is_none() && self.connecting.is_none() {
            self.search();
        }
    }

    pub(crate) fn selected_host(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub(crate) fn summary(&self) -> Option<(String, String, usize)> {
        let host = self.selected.as_deref()?;
        let status = self.status.as_ref()?;
        let count = self.files.len();
        Some((host.to_string(), status_line(status, Some(count)), count))
    }

    pub(crate) fn last_dir(&self) -> Option<PathBuf> {
        self.last_dir.clone()
    }

    pub(crate) fn set_download_target(&mut self, file: RemoteFile) {
        self.download_target = Some(file);
    }

    pub(crate) fn take_download_target(&mut self) -> Option<RemoteFile> {
        self.download_target.take()
    }

    fn search(&mut self) {
        if self.scanning.is_some() || self.transfer_busy() {
            return;
        }
        let hosts = protocol::search_hosts();
        let total = hosts.len();
        if total == 0 {
            self.scanned = true;
            return;
        }
        self.scan_id = self.scan_id.wrapping_add(1);
        let id = self.scan_id;
        let done = Arc::new(AtomicUsize::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        self.scanned = false;
        self.notice = None;
        self.scanning = Some(ScanState {
            total,
            done: Arc::clone(&done),
            cancel: Arc::clone(&cancel),
        });
        let reporter = self.reporter();
        let port = self.port;
        let spawned = std::thread::Builder::new()
            .name("top-wisdom-search".into())
            .spawn(move || {
                let found = protocol::scan_hosts(&hosts, port, &done, &cancel);
                reporter.send(Event::ScanDone { id, found });
            });
        if let Err(error) = spawned {
            self.scanning = None;
            self.notice = Some(Notice::error(tr!("Couldn't start the search: {error}", error = error)));
        }
    }

    fn connect_to(&mut self, input: &str) {
        if self.connecting.is_some() || self.transfer_busy() {
            return;
        }
        let host = protocol::clean_host(input);
        if host.is_empty() {
            self.notice = Some(Notice::error(tr("Enter the printer's IP address.")));
            return;
        }
        if let Some(scan) = self.scanning.take() {
            scan.cancel.store(true, Ordering::Relaxed);
            self.scan_id = self.scan_id.wrapping_add(1);
        }
        self.connecting = Some(host.clone());
        self.notice = None;
        let reporter = self.reporter();
        let asked = host.clone();
        let port = self.port;
        let spawned = std::thread::Builder::new()
            .name("top-wisdom-connect".into())
            .spawn(move || match protocol::fetch_files(&asked, port) {
                Ok((status, files)) => reporter.send(Event::Connected {
                    host: asked,
                    status,
                    files,
                }),
                Err(error) => reporter.send(Event::ConnectFailed { host: asked, error }),
            });
        if let Err(error) = spawned {
            self.connecting = None;
            self.notice = Some(Notice::error(tr!("Couldn't start the connection: {error}", error = error)));
        }
    }

    fn refresh(&mut self) {
        let Some(host) = self.selected.clone() else {
            return;
        };
        if self.refreshing || self.transfer_busy() {
            return;
        }
        self.refreshing = true;
        self.notice = None;
        let reporter = self.reporter();
        let asked = host.clone();
        let port = self.port;
        let spawned = std::thread::Builder::new()
            .name("top-wisdom-files".into())
            .spawn(move || match protocol::fetch_files(&asked, port) {
                Ok((status, files)) => reporter.send(Event::FilesListed {
                    host: asked,
                    status,
                    files,
                }),
                Err(error) => reporter.send(Event::FilesFailed { host: asked, error }),
            });
        if let Err(error) = spawned {
            self.refreshing = false;
            self.notice = Some(Notice::error(tr!("Couldn't start the refresh: {error}", error = error)));
        }
    }

    fn start_download(&mut self, host: String, file: RemoteFile, destination: PathBuf) {
        if self.downloading.is_some() || self.transfer_busy() {
            return;
        }
        self.downloading = Some(Downloading {
            name: file.name.clone(),
            bytes: 0,
            total: u64::from(file.size),
        });
        self.notice = None;
        let reporter = self.reporter();
        let name = file.name.clone();
        let id = file.id;
        let dest = destination.clone();
        let port = self.port;
        let progress_reporter = reporter.clone();
        let mut last_report = 0u64;
        let spawned = std::thread::Builder::new()
            .name("top-wisdom-download".into())
            .spawn(move || {
                let result = protocol::download_file(&host, port, id, &dest, |bytes, total| {
                    if last_report == 0
                        || bytes == total
                        || bytes >= last_report.saturating_add(64 * 1024)
                    {
                        last_report = bytes;
                        progress_reporter.send(Event::DownloadProgress { bytes, total });
                    }
                });
                match result {
                    Ok(()) => reporter.send(Event::Downloaded { name, dest }),
                    Err(error) => reporter.send(Event::DownloadFailed { name, error }),
                }
            });
        if let Err(error) = spawned {
            self.downloading = None;
            self.notice = Some(Notice::error(tr!("Couldn't start the download: {error}", error = error)));
        }
    }

    /// Queue files chosen in the file picker. Each is checked against the
    /// printer's listing (and its name rules) before it is sent.
    pub(crate) fn upload_files(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.selected.is_none() {
            self.notice = Some(Notice::error(tr("Connect to a printer before uploading files.")));
            return;
        }
        if self.conflict.is_some() {
            return;
        }
        self.notice = None;
        self.queue.extend(paths);
        self.advance_uploads();
    }

    fn advance_uploads(&mut self) {
        if self.upload.is_some() || self.conflict.is_some() {
            return;
        }
        if self.selected.is_none() {
            self.queue.clear();
            return;
        }
        while let Some(path) = self.queue.pop_front() {
            let Some(original) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                self.notice = Some(Notice::error(tr!(
                    "Couldn't read the name of {path}",
                    path = path.display().to_string()
                )));
                continue;
            };
            let target = protocol::canonical_name(&original);
            let taken: Vec<String> = self.files.iter().map(|file| file.name.clone()).collect();
            let issue = protocol::validate_upload_name(&original).err();
            let exists = protocol::is_taken(&target, &taken);
            if exists || issue.is_some() {
                let suggested = protocol::suggest_name(&target, &taken);
                let kind = if exists {
                    ConflictKind::Exists
                } else {
                    ConflictKind::BadName(issue.unwrap_or(NameIssue::Characters))
                };
                self.conflict = Some(Conflict {
                    path,
                    original,
                    target: suggested,
                    kind,
                    error: None,
                    focus: true,
                });
                return;
            }
            self.start_upload(path, target);
            return;
        }
    }

    fn start_upload(&mut self, path: PathBuf, target: String) {
        let Some(host) = self.selected.clone() else {
            self.queue.clear();
            return;
        };
        let total = std::fs::metadata(&path).map(|data| data.len()).unwrap_or(0);
        self.upload = Some(Uploading { name: target.clone(), sent: 0, total });
        self.notice = None;
        let reporter = self.reporter();
        let progress_reporter = reporter.clone();
        let name = target.clone();
        let port = self.port;
        let mut last_report = 0u64;
        let spawned = std::thread::Builder::new()
            .name("top-wisdom-upload".into())
            .spawn(move || {
                let result = protocol::upload_file(&host, port, &path, &name, |sent, total| {
                    if sent == total
                        || last_report == 0
                        || sent >= last_report.saturating_add(64 * 1024)
                    {
                        last_report = sent;
                        progress_reporter.send(Event::UploadProgress { sent, total });
                    }
                });
                match result {
                    Ok((status, files)) => reporter.send(Event::Uploaded { target: name, status, files }),
                    Err(protocol::UploadError::Conflict { status, files, .. }) => {
                        reporter.send(Event::UploadConflict { path, target: name, status, files })
                    }
                    Err(error) => reporter.send(Event::UploadFailed {
                        target: name,
                        error: error.to_string(),
                    }),
                }
            });
        if let Err(error) = spawned {
            self.upload = None;
            self.queue.clear();
            self.notice = Some(Notice::error(tr!("Couldn't start the upload: {error}", error = error)));
        }
    }

    /// Collect worker events; called before the page is drawn each frame.
    pub(in crate::wlan) fn poll(&mut self, ctx: &egui::Context) {
        self.ctx = Some(ctx.clone());
        loop {
            let Ok(event) = self.rx.try_recv() else {
                break;
            };
            match event {
                Event::ScanDone { id, found } => {
                    if id != self.scan_id {
                        continue;
                    }
                    self.scanning = None;
                    self.scanned = true;
                    // The newest scan replaces the list: hosts that are no
                    // longer there must not stay behind as if they were.
                    let mut fresh: Vec<Found> = found
                        .into_iter()
                        .map(|hit| Found { host: hit.host, status: hit.status })
                        .collect();
                    if let Some(selected) = self.selected.clone()
                        && !fresh.iter().any(|f| f.host == selected)
                        && let Some(old) = self.found.iter().find(|f| f.host == selected)
                    {
                        // Keep a manually addressed printer in the list.
                        fresh.push(old.clone());
                    }
                    let only_new_hit = self.selected.is_none() && fresh.len() == 1;
                    self.found = fresh;
                    if only_new_hit && self.connecting.is_none() {
                        let host = self.found[0].host.clone();
                        self.connect_to(&host);
                    }
                }
                Event::Connected { host, status, files } => {
                    self.connecting = None;
                    if let Some(existing) = self.found.iter_mut().find(|f| f.host == host) {
                        existing.status = status.clone();
                    } else {
                        self.found.push(Found { host: host.clone(), status: status.clone() });
                    }
                    self.selected = Some(host);
                    self.status = Some(status);
                    self.files = files;
                    self.notice = None;
                }
                Event::ConnectFailed { host, error } => {
                    if self.connecting.as_deref() == Some(host.as_str()) {
                        self.connecting = None;
                    }
                    if self.selected.as_deref() == Some(host.as_str()) {
                        self.status = None;
                    }
                    self.notice = Some(Notice::error(tr!(
                        "Couldn't connect to {host}: {error}",
                        host = host,
                        error = error
                    )));
                }
                Event::FilesListed { host, status, files } => {
                    if self.selected.as_deref() == Some(host.as_str()) {
                        self.refreshing = false;
                        if let Some(existing) = self.found.iter_mut().find(|f| f.host == host) {
                            existing.status = status.clone();
                        }
                        self.status = Some(status);
                        self.files = files;
                    }
                }
                Event::FilesFailed { host, error } => {
                    if self.selected.as_deref() == Some(host.as_str()) {
                        self.refreshing = false;
                        self.status = None;
                    }
                    self.notice = Some(Notice::error(tr!(
                        "Couldn't read the printer's files: {error}",
                        error = error
                    )));
                }
                Event::DownloadProgress { bytes, total } => {
                    if let Some(download) = &mut self.downloading {
                        download.bytes = bytes;
                        download.total = total;
                    }
                    ctx.request_repaint();
                }
                Event::Downloaded { name, dest } => {
                    self.downloading = None;
                    if let Some(dir) = dest.parent() {
                        self.last_dir = Some(dir.to_path_buf());
                    }
                    self.notice = Some(Notice::success(tr!(
                        "Saved {name} to {path}",
                        name = name,
                        path = dest.display().to_string()
                    )));
                }
                Event::DownloadFailed { name, error } => {
                    self.downloading = None;
                    self.notice = Some(Notice::error(tr!(
                        "Couldn't save {name}: {error}",
                        name = name,
                        error = error
                    )));
                }
                Event::UploadProgress { sent, total } => {
                    if let Some(upload) = &mut self.upload {
                        upload.sent = sent;
                        upload.total = total;
                    }
                    ctx.request_repaint();
                }
                Event::Uploaded { target, status, files } => {
                    self.upload = None;
                    self.status = Some(status);
                    self.files = files;
                    self.notice = Some(Notice::success(tr!(
                        "Uploaded {name} to the printer",
                        name = target
                    )));
                    self.advance_uploads();
                }
                Event::UploadConflict { path, target, status, files } => {
                    self.upload = None;
                    self.status = Some(status);
                    self.files = files;
                    let taken: Vec<String> =
                        self.files.iter().map(|file| file.name.clone()).collect();
                    let original = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| target.clone());
                    let suggested = protocol::suggest_name(&target, &taken);
                    self.conflict = Some(Conflict {
                        path,
                        original,
                        target: suggested,
                        kind: ConflictKind::Exists,
                        error: None,
                        focus: true,
                    });
                }
                Event::UploadFailed { target, error } => {
                    self.upload = None;
                    self.queue.clear();
                    self.notice = Some(Notice::error(tr!(
                        "Couldn't upload {name}: {error}",
                        name = target,
                        error = error
                    )));
                }
            }
        }
    }

    fn notice_ui(&self, ui: &mut egui::Ui) {
        let p = pal_ui(ui);
        match &self.notice {
            Some(notice) => match notice.kind {
                NoticeKind::Error => {
                    crate::theme::callout(ui, p.error, Icon::Warning, &notice.text);
                }
                NoticeKind::Success => {
                    ui.label(RichText::new(&notice.text).size(12.0).color(crate::sew::GOOD));
                }
                NoticeKind::Info => {
                    caption(ui, &notice.text);
                }
            },
            None => {}
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let ctx = ui.ctx().clone();
        self.ctx = Some(ctx.clone());
        let p = pal_ui(ui);
        let mut do_search = false;
        let mut do_connect: Option<String> = None;
        let mut do_refresh = false;
        let mut upload_clicked = false;
        let mut action: Option<Action> = None;

        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(tr(
                "Find a Top Wisdom / RICOMA printer on port 222, download files from it, or upload files to it.",
            ))
            .size(12.5)
            .color(p.secondary),
        );
        ui.add_space(space::S);

        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Printer")).font(semibold(13.0)).color(p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_search = !self.transfer_busy()
                    && self.scanning.is_none()
                    && self.connecting.is_none()
                    && !self.refreshing;
                if ui
                    .add_enabled(can_search, egui::Button::new(tr("Search Network")))
                    .on_hover_text(tr("Look for a printer on this network and on 192.168.2.x"))
                    .clicked()
                {
                    do_search = true;
                }
                if self.scanning.is_some() {
                    ui.spinner();
                }
            });
        });

        ui.horizontal(|ui| {
            let button_w = 78.0;
            let field_w = (ui.available_width() - button_w - space::S).max(80.0);
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.address)
                    .hint_text(tr("Printer IP, e.g. 192.168.2.50"))
                    .desired_width(field_w),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let can_connect = !self.transfer_busy()
                && self.connecting.is_none()
                && !self.refreshing
                && !self.address.trim().is_empty();
            let clicked = ui
                .add_enabled(
                    can_connect,
                    egui::Button::new(tr("Connect")).min_size(Vec2::new(button_w, 0.0)),
                )
                .clicked();
            if clicked || (enter && can_connect) {
                do_connect = Some(self.address.clone());
            }
        });

        if let Some(scan) = &self.scanning {
            let done = scan.done.load(Ordering::Relaxed).min(scan.total);
            let total = scan.total.max(1);
            ui.add_space(space::XS);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tr!(
                        "Looking for printers on port 222… {done}/{total}",
                        done = done,
                        total = total
                    ))
                    .size(12.0),
                );
            });
            ui.add(
                egui::ProgressBar::new(done as f32 / total as f32)
                    .desired_width(ui.available_width())
                    .desired_height(5.0)
                    .corner_radius(3)
                    .fill(p.accent)
                    .animate(true),
            );
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if let Some(host) = &self.connecting {
            ui.add_space(space::XS);
            ui.horizontal(|ui| {
                ui.spinner();
                caption(ui, tr!("Connecting to {host}…", host = host));
            });
        } else if self.refreshing {
            ui.add_space(space::XS);
            ui.horizontal(|ui| {
                ui.spinner();
                caption(ui, tr("Reading the printer's files…"));
            });
        }

        if !self.found.is_empty() {
            ui.add_space(space::XS);
            egui::ScrollArea::vertical()
                .id_salt("top-wisdom-found-printers")
                .max_height(118.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for found in &self.found {
                        let selected = self.selected.as_deref() == Some(found.host.as_str());
                        ui.horizontal(|ui| {
                            let picked = ui
                                .selectable_label(selected, &found.host)
                                .on_hover_text(tr("Connect to this printer"))
                                .clicked();
                            let can_switch = !self.transfer_busy() && self.connecting.is_none();
                            if picked && !selected && can_switch {
                                do_connect = Some(found.host.clone());
                            }
                            caption(ui, status_line(&found.status, None));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if selected {
                                    ui.label(
                                        RichText::new(tr("Connected"))
                                            .size(11.5)
                                            .color(crate::sew::GOOD),
                                    );
                                } else if ui
                                    .add_enabled(can_switch, egui::Button::new(tr("Connect")))
                                    .clicked()
                                {
                                    do_connect = Some(found.host.clone());
                                }
                            });
                        });
                    }
                });
        }

        if self.scanned
            && self.scanning.is_none()
            && self.found.is_empty()
            && self.selected.is_none()
            && self.connecting.is_none()
            && self.notice.is_none()
        {
            ui.add_space(space::XS);
            caption(
                ui,
                tr("No printers found on port 222. Check that the printer is on and on this network, or enter its IP address above."),
            );
        }

        self.notice_ui(ui);

        ui.add_space(space::M);
        crate::theme::hline(ui);
        ui.add_space(space::S);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Files on Printer"))
                    .font(semibold(13.0))
                    .color(p.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_refresh = self.selected.is_some()
                    && !self.transfer_busy()
                    && self.connecting.is_none()
                    && !self.refreshing;
                if ui
                    .add_enabled(can_refresh, egui::Button::new(tr("Refresh")))
                    .on_hover_text(tr("Read the printer's file list again"))
                    .clicked()
                {
                    do_refresh = true;
                }
            });
        });

        if let Some(host) = &self.selected {
            let no_error = !matches!(self.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Error));
            if let Some(status) = &self.status
                && no_error
            {
                let line = tr!(
                    "Connected to {host} · {status}",
                    host = host,
                    status = status_line(status, Some(self.files.len()))
                );
                ui.label(RichText::new(line).size(12.0).color(crate::sew::GOOD));
            }
            if self.files.is_empty() {
                if !self.refreshing {
                    caption(ui, tr("No files on the printer."));
                }
            } else {
                ui.add_space(space::XS);
                egui::ScrollArea::vertical()
                    .id_salt("top-wisdom-remote-files")
                    .max_height(172.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (index, file) in self.files.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(2.0);
                            }
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&file.name).size(12.5).color(p.text));
                                caption(ui, wlan::bytes(u64::from(file.size)));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let can_download = !self.transfer_busy()
                                            && self.connecting.is_none()
                                            && !self.refreshing;
                                        let clicked = ui
                                            .add_enabled(
                                                can_download,
                                                egui::Button::new(tr("Download")),
                                            )
                                            .on_hover_text(tr(
                                                "Save a copy of this file on this computer",
                                            ))
                                            .clicked();
                                        if clicked && action.is_none() {
                                            action = Some(Action::Download(file.clone()));
                                        }
                                    },
                                );
                            });
                        }
                    });
            }
        } else {
            caption(ui, tr("Connect to a printer to see its files."));
        }

        if let Some(download) = &self.downloading {
            let value = if download.total > 0 {
                (download.bytes as f32 / download.total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ui.add_space(space::XS);
            ui.label(
                RichText::new(tr!("Saving “{name}”…", name = download.name))
                    .size(12.0)
                    .color(p.secondary),
            );
            ui.add(
                egui::ProgressBar::new(value)
                    .desired_width(ui.available_width())
                    .desired_height(5.0)
                    .corner_radius(3)
                    .fill(p.accent)
                    .animate(true),
            );
        }

        ui.add_space(space::M);
        crate::theme::hline(ui);
        ui.add_space(space::S);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Upload to Printer"))
                    .font(semibold(13.0))
                    .color(p.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_upload = self.selected.is_some()
                    && !self.transfer_busy()
                    && self.connecting.is_none()
                    && !self.refreshing;
                if ui
                    .add_enabled(can_upload, egui::Button::new(tr("Upload Files…")))
                    .clicked()
                {
                    upload_clicked = true;
                }
            });
        });
        caption(
            ui,
            tr("Conflicts are never overwritten: if a name is already on the printer, Top Wisdom Connect shows a warning and asks you to rename the file."),
        );

        if let Some(upload) = &self.upload {
            let value = if upload.total > 0 {
                (upload.sent as f32 / upload.total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ui.add_space(space::XS);
            ui.label(
                RichText::new(tr!("Uploading “{name}”…", name = upload.name))
                    .size(12.0)
                    .color(p.secondary),
            );
            ui.add(
                egui::ProgressBar::new(value)
                    .desired_width(ui.available_width())
                    .desired_height(5.0)
                    .corner_radius(3)
                    .fill(p.accent)
                    .animate(true),
            );
            if !self.queue.is_empty() {
                caption(
                    ui,
                    tr!("{n} more files waiting", n = self.queue.len()),
                );
            }
        }

        if do_search {
            self.search();
        }
        if let Some(host) = do_connect {
            self.connect_to(&host);
        }
        if do_refresh {
            self.refresh();
        }
        if upload_clicked && action.is_none() {
            action = Some(Action::Upload);
        }
        action
    }

    /// The rename warning for an upload that collides with a file already
    /// on the printer (or whose name the printer cannot hold as typed).
    fn conflict_dialog(&mut self, ctx: &egui::Context) {
        if self.conflict.is_none() {
            return;
        }
        let taken: Vec<String> = self.files.iter().map(|file| file.name.clone()).collect();
        let mut submit = false;
        let mut cancel = false;
        let shown = {
            let Some(prompt) = self.conflict.as_mut() else {
                return;
            };
            dialog::show(
                ctx,
                egui::Id::unique("top-wisdom-rename"),
                dialog::Place::Center,
                |ui| {
                    let palette = pal_ui(ui);
                    let (title, warning) = match prompt.kind {
                        ConflictKind::Exists => (
                            tr("File Already on Printer"),
                            tr!(
                                "“{name}” is already on the printer. Choose a different name to upload it. Existing files are never overwritten.",
                                name = protocol::canonical_name(&prompt.original)
                            ),
                        ),
                        ConflictKind::BadName(issue) => {
                            (tr("Rename File"), issue_text(issue).to_string())
                        }
                    };
                    dialog::heading(ui, title);
                    crate::theme::callout(ui, palette.warning, Icon::Warning, &warning);
                    ui.add_space(space::S);
                    let label = ui.label(tr("New name"));
                    let field = ui
                        .add(
                            egui::TextEdit::singleline(&mut prompt.target)
                                .desired_width(ui.available_width()),
                        )
                        .labelled_by(label.id);
                    field.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("New name"))
                    });
                    if prompt.focus {
                        field.request_focus();
                        prompt.focus = false;
                    }
                    if let Some(error) = &prompt.error {
                        ui.label(RichText::new(error).size(12.0).color(palette.error));
                    }
                    caption(
                        ui,
                        tr("Up to 8 characters before a 3-letter extension, or up to 14 characters with no extension."),
                    );

                    let enter = field.has_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let mut clicked_upload = false;
                    let mut clicked_cancel = false;
                    dialog::buttons(ui, |ui| {
                        if dialog::primary(ui, tr("Upload"), true).clicked() {
                            clicked_upload = true;
                        }
                        if dialog::secondary(ui, tr("Cancel")).clicked() {
                            clicked_cancel = true;
                        }
                    });
                    if clicked_upload || enter {
                        let candidate = prompt.target.trim().to_string();
                        let mut problem = None;
                        match protocol::validate_upload_name(&candidate) {
                            Err(issue) => problem = Some(issue_text(issue).to_string()),
                            Ok(()) => {
                                if protocol::is_taken(&candidate, &taken) {
                                    problem = Some(tr(
                                        "That name is already on the printer. Choose another.",
                                    ).to_string());
                                }
                            }
                        }
                        if let Some(error) = problem {
                            prompt.error = Some(error);
                        } else {
                            prompt.target = candidate;
                            submit = true;
                        }
                    }
                    if clicked_cancel {
                        cancel = true;
                    }
                },
            )
        };
        if shown.should_close() && !submit && !cancel {
            cancel = true;
        }
        if submit
            && let Some(prompt) = self.conflict.take()
        {
            self.start_upload(prompt.path, prompt.target);
            return;
        }
        if cancel {
            self.conflict = None;
            self.queue.clear();
            self.notice = Some(Notice::info(tr("Upload cancelled.")));
        }
    }
}

impl Studio {
    /// Send window and Settings both come here.
    pub(crate) fn open_top_wisdom_connect(&mut self, ctx: &egui::Context) {
        if self.settings_ui.open {
            self.settings_ui.open = false;
        }
        self.wlan.open = true;
        self.wlan.page = crate::wlan::Page::TopWisdom;
        self.wlan.shown_page = crate::wlan::Page::TopWisdom;
        self.wlan.slide = None;
        self.wlan.top_wisdom.on_open(ctx);
    }

    pub(crate) fn top_wisdom_panel(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.wlan.top_wisdom.poll(&ctx);
        let action = self.wlan.top_wisdom.ui(ui);
        match action {
            Some(Action::Download(file)) => {
                let safe = file.name.replace(['/', '\\'], "_");
                let safe = if safe.trim().is_empty() {
                    "design.dst".to_string()
                } else {
                    safe
                };
                self.wlan.top_wisdom.set_download_target(file);
                let mut request = crate::file_dialog::Request::save().file_name(safe);
                if let Some(dir) = self.wlan.top_wisdom.last_dir() {
                    request = request.directory(Some(dir));
                }
                self.file_dialog(request, crate::file_dialog::Then::TopWisdomDownload);
            }
            Some(Action::Upload) => {
                self.file_dialog(
                    crate::file_dialog::Request::open().several(),
                    crate::file_dialog::Then::TopWisdomUpload,
                );
            }
            None => {}
        }
        self.wlan.top_wisdom.conflict_dialog(&ctx);
    }

    /// Settings › Top Wisdom Connect: a summary and the way into the window.
    pub(crate) fn settings_top_wisdom(&mut self, ui: &mut egui::Ui) {
        let p = pal_ui(ui);
        crate::settings::group(ui, NAME, true);
        ui.label(
            RichText::new(tr(
                "Manage the files on a Top Wisdom / RICOMA embroidery printer over the network on port 222.",
            ))
            .size(12.5)
            .color(p.secondary),
        );
        ui.add_space(space::S);
        if let Some((host, status, _)) = self.wlan.top_wisdom.summary() {
            ui.label(RichText::new(host).size(13.0).color(p.text));
            caption(ui, status);
        } else if self.wlan.top_wisdom.selected_host().is_some() {
            caption(ui, tr("Checking the printer…"));
        } else {
            caption(ui, tr("Not connected. Search the network or enter the printer's IP address."));
        }
        ui.add_space(space::M);
        if ui.button(tr("Open Top Wisdom Connect…")).clicked() {
            let ctx = ui.ctx().clone();
            self.open_top_wisdom_connect(&ctx);
        }
        ui.add_space(space::S);
        caption(
            ui,
            tr("Top Wisdom Connect finds the printer on the local network or by IP address, reads its file list, downloads files from it, and uploads files to it. If a file name already exists, it warns you and asks you to rename it."),
        );
    }

    /// The file picker answered with one or more local files to upload.
    pub(crate) fn top_wisdom_upload_files(&mut self, paths: Vec<PathBuf>) {
        self.wlan.top_wisdom.upload_files(paths);
    }

    /// The save dialog answered for a remote file (`None`: cancelled).
    pub(crate) fn top_wisdom_download_chosen(&mut self, path: Option<PathBuf>) {
        let Some(file) = self.wlan.top_wisdom.take_download_target() else {
            return;
        };
        let Some(path) = path else {
            return;
        };
        let Some(host) = self.wlan.top_wisdom.selected_host().map(str::to_owned) else {
            self.wlan.top_wisdom.notice = Some(Notice::error(tr(
                "Choose a printer before downloading a file.",
            )));
            return;
        };
        self.wlan.top_wisdom.start_download(host, file, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::Instant;

    fn remote(name: &str, id: u16) -> RemoteFile {
        RemoteFile { name: name.to_string(), id, size: 128 }
    }

    fn temp_file(tag: &str, name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("top-wisdom-ui-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, b"design").unwrap();
        path
    }

    #[test]
    fn conflicting_upload_waits_for_a_new_name() {
        let path = temp_file("conflict", "design.dst");
        let mut panel = Panel::default();
        panel.selected = Some("127.0.0.1".to_string());
        panel.status = Some(PrinterStatus { file_count: 1, code: 1, info1: 0, info2: 0 });
        panel.files = vec![remote("DESIGN.DST", 1)];
        panel.upload_files(vec![path.clone()]);
        assert!(panel.upload.is_none(), "nothing should be sent before a rename");
        let prompt = panel.conflict.as_ref().expect("conflict warning");
        assert!(matches!(prompt.kind, ConflictKind::Exists));
        assert_eq!(prompt.original, "design.dst");
        assert_eq!(prompt.target, "design-2.dst");
        assert_eq!(prompt.path, path);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_conflict_found_by_the_printer_reopens_the_rename_warning() {
        let path = temp_file("race", "design.dst");
        let mut panel = Panel::default();
        panel.selected = Some("127.0.0.1".to_string());
        panel.upload = Some(Uploading { name: "design.dst".into(), sent: 0, total: 6 });
        panel.tx.send(Event::UploadConflict {
            path: path.clone(),
            target: "design.dst".into(),
            status: PrinterStatus { file_count: 1, code: 8, info1: 0, info2: 0 },
            files: vec![remote("design.dst", 4)],
        }).unwrap();
        panel.poll(&egui::Context::default());
        assert!(panel.upload.is_none());
        assert_eq!(panel.files, vec![remote("design.dst", 4)]);
        let prompt = panel.conflict.as_ref().expect("conflict warning");
        assert!(matches!(prompt.kind, ConflictKind::Exists));
        assert_eq!(prompt.target, "design-2.dst");
        assert_eq!(prompt.path, path);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn names_the_printer_cannot_hold_also_ask_for_a_rename() {
        let path = temp_file("long", "averylongname.dst");
        let mut panel = Panel::default();
        panel.selected = Some("127.0.0.1".to_string());
        panel.upload_files(vec![path.clone()]);
        assert!(panel.upload.is_none());
        let prompt = panel.conflict.as_ref().expect("rename warning");
        assert!(matches!(prompt.kind, ConflictKind::BadName(NameIssue::TooLong)));
        assert!(protocol::validate_upload_name(&prompt.target).is_ok());
        assert_ne!(prompt.target, "averylongname.dst");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_new_scan_replaces_the_old_results() {
        let mut panel = Panel::default();
        let status = PrinterStatus { file_count: 2, code: 1, info1: 0, info2: 0 };
        let hit = |host: &str, count: u16| protocol::Discovered {
            host: host.to_string(),
            status: PrinterStatus { file_count: count, ..status.clone() },
        };
        panel.tx.send(Event::ScanDone {
            id: 0,
            found: vec![hit("192.168.2.10", 2), hit("192.168.2.11", 1)],
        }).unwrap();
        panel.poll(&egui::Context::default());
        assert_eq!(panel.found.len(), 2);
        assert!(panel.upload.is_none() && panel.connecting.is_none());

        // A later scan with nothing found must not leave the old printers
        // listed (and must not auto-connect to one).
        panel.tx.send(Event::ScanDone { id: 0, found: Vec::new() }).unwrap();
        panel.poll(&egui::Context::default());
        assert!(panel.found.is_empty());
        assert!(panel.scanned);
        assert!(panel.connecting.is_none());
    }

    fn put16(bytes: &mut [u8], at: usize, value: u16) {
        bytes[at..at + 2].copy_from_slice(&value.to_be_bytes());
    }

    fn put32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }

    fn read_frame(stream: &mut TcpStream) -> ([u8; 50], Vec<u8>) {
        let mut header = [0u8; 50];
        stream.read_exact(&mut header).unwrap();
        let len = u16::from_be_bytes([header[29], header[30]]) as usize;
        let mut payload = vec![0u8; len];
        if len > 0 {
            stream.read_exact(&mut payload).unwrap();
        }
        (header, payload)
    }

    fn write_status(stream: &mut TcpStream, files: u16) {
        let mut header = [0u8; 50];
        put16(&mut header, 0, 3);
        put16(&mut header, 13, files);
        header[16] = 1;
        stream.write_all(&header).unwrap();
        stream.flush().unwrap();
    }

    fn write_listing(stream: &mut TcpStream, files: &[(&str, u16, u32)]) {
        let mut payload = Vec::new();
        for (name, id, size) in files {
            let mut entry = [0u8; 20];
            entry[..name.len().min(12)].copy_from_slice(&name.as_bytes()[..name.len().min(12)]);
            put16(&mut entry, 12, *id);
            put32(&mut entry, 14, *size);
            payload.extend_from_slice(&entry);
        }
        let mut header = [0u8; 50];
        put16(&mut header, 0, 9);
        put16(&mut header, 27, files.len() as u16);
        put16(&mut header, 29, payload.len() as u16);
        stream.write_all(&header).unwrap();
        stream.write_all(&payload).unwrap();
        stream.flush().unwrap();
    }

    fn upload_mock_server() -> (u16, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline, "the upload never connected");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("accept failed: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            write_status(&mut stream, 1);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 12);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 8);
            write_listing(&mut stream, &[("DESIGN.DST", 0, 128)]);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 5);

            let mut received = Vec::new();
            loop {
                let (header, payload) = read_frame(&mut stream);
                assert_eq!(u16::from_be_bytes([header[0], header[1]]), 0);
                assert_eq!(&header[13..20], b"renamed");
                assert_eq!(&header[21..24], b"dst");
                received.extend_from_slice(&payload);
                if header[12] & 1 != 0 {
                    break;
                }
            }
            assert_eq!(received, b"design");
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 8);
            write_listing(
                &mut stream,
                &[("DESIGN.DST", 0, 128), ("RENAMED.DST", 1, 6)],
            );
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 5);
        });
        (port, handle)
    }

    #[test]
    fn the_rename_warning_checks_names_and_uploads_the_new_one() {
        use egui_kittest::kittest::Queryable;
        let (port, server) = upload_mock_server();
        let path = temp_file("dialog", "design.dst");
        let mut panel = Panel::default();
        panel.port = port;
        panel.selected = Some("127.0.0.1".to_string());
        panel.status = Some(PrinterStatus { file_count: 1, code: 1, info1: 0, info2: 0 });
        panel.files = vec![remote("DESIGN.DST", 1)];
        panel.upload_files(vec![path.clone()]);
        assert!(panel.conflict.is_some());

        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(520.0, 760.0))
            .build_ui_state(
                |ui, panel: &mut Panel| {
                    let ctx = ui.ctx().clone();
                    panel.poll(&ctx);
                    let _ = panel.ui(ui);
                    panel.conflict_dialog(&ctx);
                },
                panel,
            );
        h.run_steps(3);
        assert!(h.state().conflict.is_some());
        // The warning opens on the suggested free name and the Upload
        // button checks it against the printer's list again.
        assert_eq!(h.state().conflict.as_ref().unwrap().target, "design-2.dst");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "New name")
            .type_text("DESIGN.DST");
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Upload")
            .click();
        h.run_steps(2);
        assert!(h.state().upload.is_none(), "a taken name must not upload");
        let prompt = h.state().conflict.as_ref().expect("warning stays open");
        assert!(prompt.error.is_some());
        assert_eq!(prompt.target, "DESIGN.DST");

        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "New name")
            .click();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "New name")
            .type_text("renamed.dst");
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Upload")
            .click();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            h.run_steps(1);
            let panel = h.state();
            if panel.conflict.is_none()
                && panel.upload.is_none()
                && panel.notice.as_ref().is_some_and(|n| n.kind == NoticeKind::Success)
            {
                break;
            }
            assert!(Instant::now() < deadline, "the upload did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        server.join().unwrap();
        assert_eq!(h.state().files.len(), 2);
        assert!(h.state().files.iter().any(|f| f.name == "RENAMED.DST"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn settings_opens_the_top_wisdom_window() {
        use egui_kittest::kittest::Queryable;
        let mut studio = crate::app::Studio::with_file(None, None);
        studio.open_settings(crate::settings::Section::TopWisdom);
        // A selected printer means the window refreshes instead of scanning;
        // port 1 refuses at once, so no network is touched.
        studio.wlan.top_wisdom.selected = Some("127.0.0.1".to_string());
        studio.wlan.top_wisdom.port = 1;
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(1000.0, 720.0))
            .build_ui_state(
                |ui, studio: &mut crate::app::Studio| studio.frame(ui),
                studio,
            );
        h.run_steps(3);
        assert_eq!(
            h.state().settings_ui.section,
            crate::settings::Section::TopWisdom
        );
        assert!(h.query_by_label("Open Top Wisdom Connect…").is_some());
        h.get_by_label("Open Top Wisdom Connect…").click();
        h.run_steps(3);
        assert!(h.state().wlan.open);
        assert!(!h.state().settings_ui.open);
        assert_eq!(h.state().wlan.page, crate::wlan::Page::TopWisdom);
        assert_eq!(h.state().wlan.shown_page, crate::wlan::Page::TopWisdom);
    }
}
