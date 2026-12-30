//! Top Wisdom Connect: find a Top Wisdom / RICOMA printer (EMB Link
//! protocol) on port 222 and upload the design being edited. The printer's
//! file list is read only to check for name conflicts. When a name is
//! already on the printer, a warning asks whether to override the existing
//! file or upload it under a new name.

mod protocol;

use super::*;
use crate::dialog;
use crate::theme::{caption, pal_ui, space};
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

struct Uploading {
    name: String,
    sent: u64,
    total: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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

/// A file waiting to be uploaded. `name` is the name to show on the printer;
/// `None` uses the local file name, as an Upload Design or picked file does.
struct Queued {
    path: PathBuf,
    name: Option<String>,
}

enum Action {
    UploadDesign,
}

enum Event {
    ScanDone { id: u64, found: Vec<protocol::Discovered> },
    Connected { host: String, status: PrinterStatus, files: Vec<RemoteFile> },
    ConnectFailed { host: String, error: String },
    FilesListed { host: String, status: PrinterStatus, files: Vec<RemoteFile> },
    FilesFailed { host: String, error: String },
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
    upload: Option<Uploading>,
    queue: VecDeque<Queued>,
    conflict: Option<Conflict>,
    notice: Option<Notice>,
    save_prompt: bool,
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
            upload: None,
            queue: VecDeque::new(),
            conflict: None,
            notice: None,
            save_prompt: false,
            tx,
            rx,
            ctx: None,
        }
    }
}

fn status_line(status: &PrinterStatus, _count: Option<usize>) -> String {
    if status.ready() {
        tr("Ready").to_string()
    } else {
        tr!("Printer status {code}", code = status.code)
    }
}

/// The DST file name to export and upload for a design: its name with
/// characters the computer or the printer cannot hold replaced.
fn upload_file_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii()
                && !c.is_ascii_control()
                && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                c
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches(|c: char| c == ' ' || c == '.');
    let stem = if cleaned.is_empty() { "design" } else { cleaned };
    format!("{stem}.dst")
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

/// ZigZag Connect's dialog buttons, so this window has the same style.
fn accent_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    dialog::primary(ui, label, enabled)
}

fn quiet_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    if enabled {
        dialog::secondary(ui, label)
    } else {
        dialog::primary(ui, label, false)
    }
}

impl Panel {
    fn reporter(&self) -> Reporter {
        Reporter { tx: self.tx.clone(), ctx: self.ctx.clone() }
    }

    fn transfer_busy(&self) -> bool {
        self.upload.is_some()
            || (!self.queue.is_empty() && self.selected.is_some())
            || self.conflict.is_some()
            || self.save_prompt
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

    /// Queue files to upload. Each is checked against the
    /// printer's listing (and its name rules) before it is sent.
    pub(crate) fn upload_files(&mut self, paths: Vec<PathBuf>) {
        let items = paths
            .into_iter()
            .map(|path| Queued { path, name: None })
            .collect();
        self.queue_uploads(items);
    }

    /// Queue files with names chosen for the printer. Split Large Design
    /// uses short DST names such as `R1C1.dst`, while the files on disk keep
    /// their longer names. An already connected printer starts at once; an
    /// unconnected one waits until the page connects to a printer.
    pub(crate) fn upload_files_as(&mut self, files: Vec<(PathBuf, String)>) {
        let items = files
            .into_iter()
            .map(|(path, name)| Queued {
                path,
                name: Some(name),
            })
            .collect();
        self.queue_uploads(items);
    }

    fn queue_uploads(&mut self, items: Vec<Queued>) {
        if items.is_empty() || self.conflict.is_some() {
            return;
        }
        self.notice = None;
        self.queue.extend(items);
        if self.selected.is_some() {
            self.advance_uploads();
        }
    }

    fn advance_uploads(&mut self) {
        if self.upload.is_some() || self.conflict.is_some() {
            return;
        }
        if self.selected.is_none() {
            return;
        }
        while let Some(item) = self.queue.pop_front() {
            let original = match item.name {
                Some(name) => name,
                None => {
                    let Some(name) = item
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                    else {
                        self.notice = Some(Notice::error(tr!(
                            "Couldn't read the name of {path}",
                            path = item.path.display().to_string()
                        )));
                        continue;
                    };
                    name
                }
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
                    path: item.path,
                    original,
                    target: suggested,
                    kind,
                    error: None,
                    focus: true,
                });
                return;
            }
            self.start_upload(item.path, target, false);
            return;
        }
    }

    fn start_upload(&mut self, path: PathBuf, target: String, overwrite: bool) {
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
                let result = protocol::upload_file(&host, port, &path, &name, overwrite, |sent, total| {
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
                    self.advance_uploads();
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
                    // The name that clashed is the printer name that was sent,
                    // not the local file name (split tiles have longer names).
                    let original = target.clone();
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
                    ui.colored_label(p.error, &notice.text);
                }
                NoticeKind::Success => {
                    ui.colored_label(crate::sew::GOOD, &notice.text);
                }
                NoticeKind::Info => {
                    ui.label(&notice.text);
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
        let mut upload_clicked = false;
        let mut action: Option<Action> = None;

        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = space::S;
        ui.label(tr(
            "Find a Top Wisdom / RICOMA printer on port 222 and upload the design you're editing to it.",
        ));

        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Printer")).size(16.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_search = !self.transfer_busy()
                    && self.scanning.is_none()
                    && self.connecting.is_none()
                    && !self.refreshing;
                if accent_button(ui, tr("Search Network"), can_search)
                    .on_hover_text(tr("Look for a printer on this network"))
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
                    .hint_text(tr("Printer IP address"))
                    .margin(egui::Margin::symmetric(10, 5))
                    .desired_width(field_w),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let can_connect = !self.transfer_busy()
                && self.connecting.is_none()
                && !self.refreshing
                && !self.address.trim().is_empty();
            let clicked = accent_button(ui, tr("Connect"), can_connect).clicked();
            if clicked || (enter && can_connect) {
                do_connect = Some(self.address.clone());
            }
        });

        if let Some(scan) = &self.scanning {
            let done = scan.done.load(Ordering::Relaxed).min(scan.total);
            let total = scan.total.max(1);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr!(
                    "Looking for printers on port 222… {done}/{total}",
                    done = done,
                    total = total
                ));
            });
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if let Some(host) = &self.connecting {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr!("Connecting to {host}…", host = host));
            });
        } else if self.refreshing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Reading the printer's files…"));
            });
        }

        if !self.found.is_empty() {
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
                            ui.label(status_line(&found.status, None));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if selected {
                                    ui.colored_label(crate::sew::GOOD, tr("Connected"));
                                } else if quiet_button(ui, tr("Connect"), can_switch).clicked() {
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
            ui.label(
                tr("No printers found on port 222. Check that the printer is on and on this network, or enter its IP address above."),
            );
        }

        self.notice_ui(ui);

        if let Some(host) = &self.selected {
            let no_error = !matches!(self.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Error));
            if let Some(status) = &self.status
                && no_error
            {
                let line = tr!(
                    "Connected to {host} · {status}",
                    host = host,
                    status = status_line(status, None)
                );
                ui.colored_label(crate::sew::GOOD, line);
            }
        }

        crate::theme::hline(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Upload to Printer")).size(16.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_upload = self.selected.is_some()
                    && !self.transfer_busy()
                    && self.connecting.is_none()
                    && !self.refreshing;
                if accent_button(ui, tr("Upload Design"), can_upload)
                    .on_hover_text(tr("Upload the design you are editing to the printer"))
                    .clicked()
                {
                    upload_clicked = true;
                }
            });
        });

        if let Some(upload) = &self.upload {
            let value = if upload.total > 0 {
                (upload.sent as f32 / upload.total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ui.label(tr!("Uploading “{name}”…", name = upload.name));
            ui.add(
                egui::ProgressBar::new(value)
                    .desired_width(ui.available_width())
                    .desired_height(4.0)
                    .corner_radius(2)
                    .fill(p.accent)
                    .animate(true),
            );
            if !self.queue.is_empty() {
                caption(
                    ui,
                    tr!("{n} more files waiting", n = self.queue.len()),
                );
            }
        } else if !self.queue.is_empty() {
            caption(
                ui,
                tr!("{n} more files waiting", n = self.queue.len()),
            );
        }

        if do_search {
            self.search();
        }
        if let Some(host) = do_connect {
            self.connect_to(&host);
        }
        if upload_clicked && action.is_none() {
            action = Some(Action::UploadDesign);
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
        let mut override_existing = false;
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
                                "“{name}” is already on the printer. Do you want to override it?",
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
                    let mut clicked_override = false;
                    let mut clicked_cancel = false;
                    dialog::buttons(ui, |ui| {
                        if dialog::primary(ui, tr("Upload"), true).clicked() {
                            clicked_upload = true;
                        }
                        if dialog::secondary(ui, tr("Cancel")).clicked() {
                            clicked_cancel = true;
                        }
                        if matches!(prompt.kind, ConflictKind::Exists) {
                            dialog::apart(ui, |ui| {
                                if dialog::secondary(ui, tr("Override")).clicked() {
                                    clicked_override = true;
                                }
                            });
                        }
                    });
                    if clicked_override {
                        prompt.error = None;
                        override_existing = true;
                    }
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
        if shown.should_close() && !submit && !override_existing && !cancel {
            cancel = true;
        }
        if override_existing
            && let Some(prompt) = self.conflict.take()
        {
            let target = protocol::canonical_name(prompt.original.trim());
            self.start_upload(prompt.path, target, true);
            return;
        }
        if submit
            && let Some(prompt) = self.conflict.take()
        {
            self.start_upload(prompt.path, prompt.target, false);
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

    /// Queue files from another window, such as Split Large Design, and open
    /// Top Wisdom Connect. Queueing before opening lets an already selected
    /// printer start at once; a new search starts and uploads when it connects.
    pub(crate) fn top_wisdom_upload_files(
        &mut self,
        files: Vec<(PathBuf, String)>,
        ctx: &egui::Context,
    ) {
        self.wlan.top_wisdom.upload_files_as(files);
        self.open_top_wisdom_connect(ctx);
    }

    pub(crate) fn top_wisdom_panel(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.wlan.top_wisdom.poll(&ctx);
        let action = self.wlan.top_wisdom.ui(ui);
        if matches!(action, Some(Action::UploadDesign)) {
            self.top_wisdom_start_upload_design();
        }
        self.wlan.top_wisdom.conflict_dialog(&ctx);
        self.top_wisdom_save_prompt(&ctx);
    }

    /// Upload Design was clicked: ask to save first when the open design has
    /// unsaved changes, otherwise prepare and upload it now.
    fn top_wisdom_start_upload_design(&mut self) {
        if self.ed.modified {
            self.wlan.top_wisdom.save_prompt = true;
        } else {
            self.top_wisdom_prepare_upload();
        }
    }

    /// Ask whether to save the open design before uploading it.
    fn top_wisdom_save_prompt(&mut self, ctx: &egui::Context) {
        if !self.wlan.top_wisdom.save_prompt {
            return;
        }
        enum Choice {
            Save,
            Cancel,
            Skip,
        }
        let name = crate::tabs::shown_name(crate::tabs::display_name(&self.ed.doc));
        let heading = tr!(
            "Do you want to save the changes you made to “{name}”?",
            name = name
        );
        let body = tr("Save it before uploading it to the printer.");
        let mut choice = None;
        let modal = dialog::show(
            ctx,
            egui::Id::unique("top-wisdom-save-prompt"),
            dialog::Place::Center,
            |ui| {
                dialog::heading(ui, &heading);
                dialog::body(ui, &body);
                dialog::buttons(ui, |ui| {
                    if dialog::primary(ui, tr("Save"), true).clicked() || dialog::enter(ui) {
                        choice = Some(Choice::Save);
                    }
                    if dialog::secondary(ui, tr("Cancel")).clicked() {
                        choice = Some(Choice::Cancel);
                    }
                    dialog::apart(ui, |ui| {
                        if dialog::secondary(ui, tr("Upload Without Saving")).clicked() {
                            choice = Some(Choice::Skip);
                        }
                    });
                });
            },
        );
        if modal.should_close() && choice.is_none() {
            choice = Some(Choice::Cancel);
        }
        match choice {
            Some(Choice::Save) => {
                self.wlan.top_wisdom.save_prompt = false;
                if self.ed.doc.path.is_some() {
                    if self.save(None) {
                        self.top_wisdom_prepare_upload();
                    } else {
                        self.wlan.top_wisdom.notice = Some(Notice::error(tr(
                            "Couldn't save the design before uploading.",
                        )));
                    }
                } else {
                    let default = format!(
                        "{}.svg",
                        if self.ed.doc.name.is_empty() {
                            "design"
                        } else {
                            &self.ed.doc.name
                        }
                    );
                    let req = crate::file_dialog::Request::save()
                        .filter("SVG", &["svg"])
                        .file_name(default)
                        .directory(self.doc_dir());
                    let tab = self.session.rec;
                    self.file_dialog(
                        req,
                        crate::file_dialog::Then::TopWisdomSaveAndUpload { tab },
                    );
                }
            }
            Some(Choice::Skip) => {
                self.wlan.top_wisdom.save_prompt = false;
                self.top_wisdom_prepare_upload();
            }
            Some(Choice::Cancel) => {
                self.wlan.top_wisdom.save_prompt = false;
            }
            None => {}
        }
    }

    /// Export the open design as DST in the temporary folder and queue it
    /// for upload. The printer's file list is read only for conflict checks.
    pub(crate) fn top_wisdom_prepare_upload(&mut self) {
        if self.wlan.top_wisdom.selected.is_none() {
            self.wlan.top_wisdom.notice = Some(Notice::error(tr(
                "Connect to a printer before uploading the design.",
            )));
            return;
        }
        let file = upload_file_name(&self.ed.doc.name);
        let dir = std::env::temp_dir().join("zigzag-top-wisdom");
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.wlan.top_wisdom.notice = Some(Notice::error(tr!(
                "Couldn't upload the design: {error}",
                error = error
            )));
            return;
        }
        let path = dir.join(file);
        if let Err(error) = self.export_to("dst", &path) {
            self.wlan.top_wisdom.notice = Some(Notice::error(tr!(
                "Couldn't upload the design: {error}",
                error = format!("{error:#}")
            )));
            return;
        }
        self.wlan.top_wisdom.upload_files(vec![path]);
    }

    /// Settings › Top Wisdom Connect: a summary and the way into the window.
    pub(crate) fn settings_top_wisdom(&mut self, ui: &mut egui::Ui) {
        crate::settings::group(ui, NAME, true);
        ui.label(tr(
            "Upload designs to a Top Wisdom / RICOMA embroidery printer over the network on port 222.",
        ));
        ui.add_space(space::S);
        if let Some((host, status, _)) = self.wlan.top_wisdom.summary() {
            ui.label(host);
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
        ui.label(tr(
            "Top Wisdom Connect finds the printer on the local network or by IP address and uploads the design you're editing to it. If a file name already exists, it warns you and lets you override it or upload it under a new name.",
        ));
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
    fn the_page_hides_the_printers_files() {
        use egui_kittest::kittest::Queryable;
        let mut panel = Panel::default();
        panel.selected = Some("127.0.0.1".to_string());
        panel.status = Some(PrinterStatus { file_count: 1, code: 1, info1: 0, info2: 0 });
        panel.files = vec![remote("DESIGN.DST", 1)];
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(520.0, 760.0))
            .build_ui_state(
                |ui, panel: &mut Panel| {
                    let ctx = ui.ctx().clone();
                    let _ = panel.ui(ui);
                    panel.conflict_dialog(&ctx);
                },
                panel,
            );
        h.run_steps(2);
        assert!(h.query_by_label("Files on Printer").is_none());
        assert!(h.query_by_label("DESIGN.DST").is_none());
        assert!(h.query_by_label("Download").is_none());
        assert!(h.query_by_label("Upload Design").is_some());
    }

    fn studio_with_design(name: &str) -> crate::app::Studio {
        let mut s = crate::app::Studio::with_file(None, None);
        s.ed.doc.name = name.into();
        let r = s.run_tool(
            "add_svg",
            &serde_json::json!({ "svg": "<svg xmlns='http://www.w3.org/2000/svg'><rect x='-150' y='-100' width='300' height='200' fill='#c81e3c'/></svg>" }),
        );
        assert!(!r.is_error, "{r:?}");
        s
    }

    fn upload_design_mock_server() -> (u16, std::thread::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);

            // First session: ask for status, then read the old listing.
            let mut stream = accept_upload(&listener, deadline);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 2);
            write_status(&mut stream, 0);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 12);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 8);
            write_listing(&mut stream, &[]);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 5);
            drop(stream);

            let mut received = Vec::new();
            loop {
                let mut stream = accept_upload(&listener, deadline);
                let (header, payload) = read_frame(&mut stream);
                assert_eq!(u16::from_be_bytes([header[0], header[1]]), 0);
                assert_eq!(&header[13..17], b"Rose");
                assert_eq!(&header[21..24], b"dst");
                received.extend_from_slice(&payload);
                write_ack(&mut stream, &header);
                let last = header[12] & 1 != 0;
                drop(stream);
                if last {
                    break;
                }
            }

            let size = received.len() as u32;
            let mut stream = accept_upload(&listener, deadline);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 2);
            write_status(&mut stream, 1);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 12);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 8);
            write_listing(&mut stream, &[("ROSE.DST", 0, size)]);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 5);
            received
        });
        (port, handle)
    }

    #[test]
    fn upload_design_exports_the_open_design_and_notifies_when_done() {
        let (port, server) = upload_design_mock_server();
        let mut s = studio_with_design("Rose");
        s.ed.modified = false;
        s.wlan.top_wisdom.port = port;
        s.wlan.top_wisdom.selected = Some("127.0.0.1".to_string());
        s.wlan.top_wisdom.status =
            Some(PrinterStatus { file_count: 0, code: 1, info1: 0, info2: 0 });
        s.top_wisdom_prepare_upload();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            s.wlan.top_wisdom.poll(&egui::Context::default());
            let panel = &s.wlan.top_wisdom;
            if panel.upload.is_none()
                && panel.conflict.is_none()
                && panel.notice.as_ref().is_some_and(|n| n.kind == NoticeKind::Success)
            {
                break;
            }
            assert!(Instant::now() < deadline, "the upload did not finish: {:?}", panel.notice.as_ref().map(|n| n.text.clone()));
            std::thread::sleep(Duration::from_millis(5));
        }
        let bytes = server.join().unwrap();
        assert!(bytes.len() > 512);
        assert!(bytes.starts_with(b"LA:"), "the uploaded file must be a DST");
        assert!(s.ed.doc.path.is_none(), "the open design must not be saved by uploading");
        assert!(!s.ed.modified);
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("zigzag-top-wisdom"));
    }

    fn serve_listing(
        listener: &TcpListener,
        deadline: Instant,
        files: &[(String, u16, u32)],
    ) {
        let mut stream = accept_upload(listener, deadline);
        let (header, _) = read_frame(&mut stream);
        assert_eq!(u16::from_be_bytes([header[0], header[1]]), 2);
        write_status(&mut stream, files.len() as u16);
        let (header, _) = read_frame(&mut stream);
        assert_eq!(u16::from_be_bytes([header[0], header[1]]), 12);
        let (header, _) = read_frame(&mut stream);
        assert_eq!(u16::from_be_bytes([header[0], header[1]]), 8);
        let rows: Vec<(&str, u16, u32)> = files
            .iter()
            .map(|(name, id, size)| (name.as_str(), *id, *size))
            .collect();
        write_listing(&mut stream, &rows);
        let (header, _) = read_frame(&mut stream);
        assert_eq!(u16::from_be_bytes([header[0], header[1]]), 5);
    }

    fn receive_listing_upload(
        listener: &TcpListener,
        deadline: Instant,
        name: &str,
        data: &[u8],
    ) {
        let dot = name.rfind('.').unwrap();
        let (base, ext) = (&name[..dot], &name[dot + 1..]);
        let mut got = Vec::new();
        loop {
            let mut stream = accept_upload(listener, deadline);
            let (header, payload) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 0);
            assert_eq!(&header[13..13 + base.len()], base.as_bytes());
            assert_eq!(&header[21..24], ext.as_bytes());
            got.extend_from_slice(&payload);
            write_ack(&mut stream, &header);
            let last = header[12] & 1 != 0;
            drop(stream);
            if last {
                break;
            }
        }
        assert_eq!(got, data);
    }

    fn folder_mock_server() -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut listing: Vec<(String, u16, u32)> = Vec::new();
            serve_listing(&listener, deadline, &listing);
            let mut seen = Vec::new();
            for (name, data) in [
                ("R1C1.dst", b"first".as_slice()),
                ("R1C2.dst", b"second".as_slice()),
            ] {
                if !seen.is_empty() {
                    // Each upload reads the listing again before sending.
                    serve_listing(&listener, deadline, &listing);
                }
                receive_listing_upload(&listener, deadline, name, data);
                listing.push((name.to_string(), listing.len() as u16, data.len() as u32));
                seen.push(name.to_string());
                serve_listing(&listener, deadline, &listing);
            }
            seen
        });
        (port, handle)
    }

    #[test]
    fn a_folder_of_split_tiles_uploads_with_short_printer_names() {
        let root = std::env::temp_dir().join(format!(
            "top-wisdom-folder-{}-folder",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("folder").join("xxx");
        std::fs::create_dir_all(&folder).unwrap();
        let first = folder.join("Rose_row1_col1.dst");
        let second = folder.join("Rose_row1_col2.dst");
        std::fs::write(&first, b"first").unwrap();
        std::fs::write(&second, b"second").unwrap();

        let (port, server) = folder_mock_server();
        let mut panel = Panel::default();
        // Queue the folder before a printer is connected; it must not block
        // the search and must start once the printer connects.
        panel.upload_files_as(vec![
            (first.clone(), "R1C1.dst".to_string()),
            (second.clone(), "R1C2.dst".to_string()),
        ]);
        assert!(panel.upload.is_none());
        assert_eq!(panel.queue.len(), 2);
        assert!(!panel.transfer_busy(), "waiting files must not block connecting");
        panel.port = port;
        panel.selected = Some("127.0.0.1".to_string());
        panel.status = Some(PrinterStatus { file_count: 0, code: 1, info1: 0, info2: 0 });
        panel.advance_uploads();

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            panel.poll(&egui::Context::default());
            if panel.upload.is_none()
                && panel.conflict.is_none()
                && panel.queue.is_empty()
                && panel.files.len() == 2
            {
                break;
            }
            assert!(Instant::now() < deadline, "the folder upload did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(server.join().unwrap(), vec!["R1C1.dst", "R1C2.dst"]);
        let names: Vec<&str> = panel.files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, vec!["R1C1.dst", "R1C2.dst"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn save_prompt_saves_the_open_design_then_uploads_it() {
        use egui_kittest::kittest::Queryable;
        let (port, server) = upload_design_mock_server();
        let mut s = studio_with_design("Rose");
        let dir = std::env::temp_dir().join(format!("top-wisdom-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let svg_path = dir.join("Rose.svg");
        s.ed.doc.path = Some(svg_path.clone());
        s.ed.modified = true;
        s.wlan.top_wisdom.port = port;
        s.wlan.top_wisdom.selected = Some("127.0.0.1".to_string());
        s.wlan.top_wisdom.status =
            Some(PrinterStatus { file_count: 0, code: 1, info1: 0, info2: 0 });

        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::new(520.0, 760.0))
            .build_ui_state(
                |ui, s: &mut crate::app::Studio| s.top_wisdom_panel(ui),
                s,
            );
        h.run_steps(3);
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Upload Design")
            .click();
        h.run_steps(3);
        assert!(h.state().wlan.top_wisdom.save_prompt);
        assert!(h.state().wlan.top_wisdom.upload.is_none());
        assert!(
            h.query_by_label("Do you want to save the changes you made to “Rose”?")
                .is_some(),
            "the upload must ask to save the modified design first"
        );
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Save")
            .click();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            h.run_steps(1);
            let panel = &h.state().wlan.top_wisdom;
            if panel.save_prompt == false
                && panel.upload.is_none()
                && panel.conflict.is_none()
                && panel.notice.as_ref().is_some_and(|n| n.kind == NoticeKind::Success)
            {
                break;
            }
            assert!(Instant::now() < deadline, "the upload did not finish: {:?}", panel.notice.as_ref().map(|n| n.text.clone()));
            std::thread::sleep(Duration::from_millis(5));
        }
        let bytes = server.join().unwrap();
        assert!(bytes.len() > 512);
        assert!(bytes.starts_with(b"LA:"));
        let saved = std::fs::read_to_string(&svg_path).unwrap();
        assert!(saved.contains("<svg"));
        assert!(!h.state().ed.modified);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("zigzag-top-wisdom"));
    }

    #[test]
    fn an_empty_design_reports_an_upload_error() {
        let mut s = crate::app::Studio::with_file(None, None);
        s.wlan.top_wisdom.selected = Some("127.0.0.1".to_string());
        s.top_wisdom_prepare_upload();
        let notice = s.wlan.top_wisdom.notice.as_ref().expect("an error notice");
        assert_eq!(notice.kind, NoticeKind::Error);
        assert!(s.wlan.top_wisdom.upload.is_none());
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("zigzag-top-wisdom"));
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
        // Split tiles keep long local names and go to the printer with short
        // ones; Override must replace the short printer name, not the local name.
        let path = temp_file("race", "Rose_row1_col1.dst");
        let mut panel = Panel::default();
        panel.selected = Some("127.0.0.1".to_string());
        panel.upload = Some(Uploading { name: "R1C1.dst".into(), sent: 0, total: 6 });
        panel.tx.send(Event::UploadConflict {
            path: path.clone(),
            target: "R1C1.dst".into(),
            status: PrinterStatus { file_count: 1, code: 8, info1: 0, info2: 0 },
            files: vec![remote("R1C1.dst", 4)],
        }).unwrap();
        panel.poll(&egui::Context::default());
        assert!(panel.upload.is_none());
        assert_eq!(panel.files, vec![remote("R1C1.dst", 4)]);
        let prompt = panel.conflict.as_ref().expect("conflict warning");
        assert!(matches!(prompt.kind, ConflictKind::Exists));
        assert_eq!(prompt.original, "R1C1.dst");
        assert_eq!(prompt.target, "R1C1-2.dst");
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
            found: vec![hit("10.0.0.10", 2), hit("10.0.0.11", 1)],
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

    fn write_ack(stream: &mut TcpStream, header: &[u8]) {
        let mut ack = [0u8; 50];
        put16(&mut ack, 0, 4);
        ack[4..8].copy_from_slice(&header[4..8]);
        ack[8..12].copy_from_slice(&header[8..12]);
        ack[12] = header[12];
        ack[13..27].copy_from_slice(&header[13..27]);
        stream.write_all(&ack).unwrap();
        stream.flush().unwrap();
    }

    fn accept_upload(listener: &TcpListener, deadline: Instant) -> TcpStream {
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    return stream;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "the upload never connected");
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("accept failed: {error}"),
            }
        }
    }

    fn upload_mock_server() -> (u16, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);

            // First session: ask for status, then read the old listing.
            let mut stream = accept_upload(&listener, deadline);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 2);
            write_status(&mut stream, 1);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 12);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 8);
            write_listing(&mut stream, &[("DESIGN.DST", 0, 128)]);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 5);
            drop(stream);

            // Each chunk comes on a fresh connection and gets command 4.
            let mut received = Vec::new();
            loop {
                let mut stream = accept_upload(&listener, deadline);
                let (header, payload) = read_frame(&mut stream);
                assert_eq!(u16::from_be_bytes([header[0], header[1]]), 0);
                assert_eq!(&header[13..20], b"renamed");
                assert_eq!(&header[21..24], b"dst");
                received.extend_from_slice(&payload);
                write_ack(&mut stream, &header);
                let last = header[12] & 1 != 0;
                drop(stream);
                if last {
                    break;
                }
            }
            assert_eq!(received, b"design");

            // The list is read again on a new session.
            let mut stream = accept_upload(&listener, deadline);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 2);
            write_status(&mut stream, 2);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 12);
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

    fn override_mock_server() -> (u16, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);

            // First session: ask for status, then read the old listing.
            let mut stream = accept_upload(&listener, deadline);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 2);
            write_status(&mut stream, 1);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 12);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 8);
            write_listing(&mut stream, &[("DESIGN.DST", 0, 128)]);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 5);
            drop(stream);

            // The override sends the same name again on a fresh connection.
            let mut received = Vec::new();
            loop {
                let mut stream = accept_upload(&listener, deadline);
                let (header, payload) = read_frame(&mut stream);
                assert_eq!(u16::from_be_bytes([header[0], header[1]]), 0);
                assert_eq!(&header[13..19], b"design");
                assert_eq!(&header[21..24], b"dst");
                received.extend_from_slice(&payload);
                write_ack(&mut stream, &header);
                let last = header[12] & 1 != 0;
                drop(stream);
                if last {
                    break;
                }
            }
            assert_eq!(received, b"design");

            // The refreshed listing shows the replaced file.
            let mut stream = accept_upload(&listener, deadline);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 2);
            write_status(&mut stream, 1);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 12);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 8);
            write_listing(&mut stream, &[("DESIGN.DST", 0, 6)]);
            let (header, _) = read_frame(&mut stream);
            assert_eq!(u16::from_be_bytes([header[0], header[1]]), 5);
        });
        (port, handle)
    }

    #[test]
    fn the_conflict_warning_can_override_the_existing_file() {
        use egui_kittest::kittest::Queryable;
        let (port, server) = override_mock_server();
        let path = temp_file("override", "design.dst");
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
        assert!(
            h.query_by_label("“design.dst” is already on the printer. Do you want to override it?")
                .is_some(),
            "the warning must ask whether to override the existing file"
        );
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Override")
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
            assert!(Instant::now() < deadline, "the override upload did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        server.join().unwrap();
        assert_eq!(h.state().files.len(), 1);
        assert_eq!(h.state().files[0].name, "DESIGN.DST");
        assert_eq!(h.state().files[0].size, 6, "the list must show the replaced file");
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
