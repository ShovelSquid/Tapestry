//! Serialized owner of the selected vault, its Store, watcher, and read model.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use tapestry_vault::index::VaultIndex;
use tapestry_vault::scan;
use tapestry_vault::{Change, Outcome, Store, VaultCmd, Watch, WatchMsg, WriteError};
use tapestry_world::World;
#[cfg(test)]
use tapestry_vault::FileChange;

const COMMAND_CAPACITY: usize = 8;
const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// How often an open world looks for what other devices saved.
const WORLD_POLL: Duration = Duration::from_millis(1000);

/// A world is open: a save typed over an older version merges rather than
/// conflicts, so the editor keeps typing instead of asking.
static WORLD_OPEN: AtomicBool = AtomicBool::new(false);

pub fn world_open() -> bool {
    WORLD_OPEN.load(Ordering::Relaxed)
}

/// Where worlds keep their mirrors; tests keep theirs out of the user's.
fn world_cache() -> PathBuf {
    #[cfg(test)]
    return std::env::temp_dir().join(format!("tapestry-test-worlds-{}", std::process::id()));
    #[cfg(not(test))]
    tapestry_world::default_cache_base()
}

/// This device's name in a world's files, made once and kept in the state
/// folder.
pub fn device_id() -> String {
    let path = crate::ide::state_dir().map(|d| d.join("device.json"));
    if let Some(id) = path
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("id")?.as_str().map(str::to_owned))
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    {
        return id;
    }
    let id = tapestry_world::world::new_id()[..12].to_owned();
    crate::ide::save_state("device.json", &serde_json::json!({ "id": id }).to_string());
    id
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultStatus {
    Loading,
    Ready,
    Error(String),
}

#[derive(Clone)]
pub struct VaultSnapshot {
    pub root: PathBuf,
    pub index: Arc<VaultIndex>,
}

#[derive(Clone)]
pub struct VaultView {
    pub status: VaultStatus,
    pub snapshot: Option<VaultSnapshot>,
}

enum Command {
    SelectRoot {
        path: PathBuf,
        create_if_missing: bool,
    },
    Rescan,
    /// Stands in for a bug that panics inside Store, scan, or the index.
    #[cfg(test)]
    Panic,
}

/// Why a folder switch wasn't sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectError {
    /// The command queue is full; trying again in a moment can work.
    Busy,
    /// The vault worker has stopped; no switch can be made.
    Stopped,
}

/// Why a write batch stopped. Commands before the failed one stay applied
/// and are reported in `WriteReport::outcomes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteFailureKind {
    /// The file changed since the caller read it.
    Conflict,
    /// A note already exists where one was to be created.
    Exists,
    /// The note or folder is not there.
    NotFound,
    /// The link or anchor can't be made, found, or described as asked.
    LinkRefused,
    /// Disk, path, or splice failure.
    Failed,
    /// No vault is open to write to.
    Stopped,
}

fn failure_kind(error: &WriteError) -> WriteFailureKind {
    match error {
        WriteError::Conflict { .. } => WriteFailureKind::Conflict,
        WriteError::Exists(_) => WriteFailureKind::Exists,
        WriteError::NotFound(_) => WriteFailureKind::NotFound,
        WriteError::SameNote
        | WriteError::NoLinkAt { .. }
        | WriteError::Link(_)
        | WriteError::Block(_) => WriteFailureKind::LinkRefused,
        WriteError::Io(_)
        | WriteError::Splice(_)
        | WriteError::BadPath(_)
        | WriteError::Symlink(_) => WriteFailureKind::Failed,
    }
}

/// The first command of a batch that failed: its position in the batch.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteFailure {
    pub index: usize,
    pub kind: WriteFailureKind,
    pub message: String,
}

/// What became of one `VaultHost::write` batch. Sent after the snapshot
/// showing its changes is published.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteReport {
    pub ticket: u64,
    /// One per applied command, in batch order, up to the failed one.
    pub outcomes: Vec<Outcome>,
    pub failure: Option<WriteFailure>,
}

struct WriteJob {
    ticket: u64,
    /// The vault the commands were made for. A job for another vault than
    /// the active one (queued just before a switch) is refused as Stopped,
    /// so it can never land in the new vault. `None` applies to whichever
    /// vault is active.
    root: Option<PathBuf>,
    cmds: Vec<VaultCmd>,
}

const NO_VAULT: &str = "No vault is open.";
const OTHER_VAULT: &str = "This change was for a vault that is no longer open.";

/// Shown once the worker has stopped, over the last snapshot it published.
const WORKER_STOPPED: &str =
    "The vault worker stopped, so this vault no longer refreshes. Restart Tapestry to open it again.";

/// The UI only sends bounded commands and clones completed immutable snapshots.
/// All filesystem, Store, Watch, and index work belongs to the worker thread.
pub struct VaultHost {
    commands: SyncSender<Command>,
    /// Unbounded on purpose: a dropped layout write would be data loss.
    writes: mpsc::Sender<WriteJob>,
    reports: Receiver<WriteReport>,
    write_sent: AtomicU64,
    worker: thread::JoinHandle<()>,
    published: Arc<Mutex<VaultView>>,
    /// Folder switches sent, and those the worker has finished (opened or
    /// failed), so the UI can tell when its own request has settled.
    sent: AtomicU64,
    settled: Arc<AtomicU64>,
    #[cfg(test)]
    watch_messages: mpsc::Sender<WatchMsg>,
}

/// Which folder the worker opens first, and what it does if it can't.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Startup {
    root: PathBuf,
    create_if_missing: bool,
    /// Opened, created if missing, when `root` can't be. It isn't
    /// remembered: the user's own choice stays in `vault.json` until they
    /// pick another folder.
    fallback: Option<PathBuf>,
    /// Write `root` to `vault.json` once it opens.
    remember_initial: bool,
    /// Vault choices are written to `vault.json` at all. Off for fresh and
    /// screenshot runs, which never write the user's state.
    persist: bool,
}

impl Startup {
    fn new(root: PathBuf, create_if_missing: bool) -> Self {
        Self {
            root,
            create_if_missing,
            fallback: None,
            remember_initial: true,
            persist: true,
        }
    }

    /// Never write `vault.json`.
    fn without_persisting(self) -> Self {
        Self {
            remember_initial: false,
            persist: false,
            ..self
        }
    }
}

/// What `vault.json` says.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Remembered {
    /// No choice has been written yet.
    Missing,
    Root(PathBuf),
    /// The file is there but can't be read or isn't a vault choice. It's
    /// left alone rather than written over with the default.
    Unusable(String),
}

/// The remembered vault if there is one, falling back to the default
/// (`world/vault`, created when missing) when it can't be opened. The
/// default is remembered only when nothing was remembered before.
fn startup_choice(remembered: Remembered, default_root: PathBuf, persist: bool) -> Startup {
    let startup = match remembered {
        Remembered::Root(path) => Startup {
            fallback: Some(default_root),
            ..Startup::new(path, false)
        },
        Remembered::Missing => Startup::new(default_root, true),
        Remembered::Unusable(why) => {
            eprintln!("vault.json is unusable, leaving it as it is: {why}");
            Startup {
                remember_initial: false,
                ..Startup::new(default_root, true)
            }
        }
    };
    if persist {
        startup
    } else {
        startup.without_persisting()
    }
}

impl VaultHost {
    /// `persist` is false for fresh and screenshot runs: they read the
    /// remembered vault but never write `vault.json`.
    pub fn start(default_root: PathBuf, persist: bool, ctx: egui::Context) -> Self {
        Self::start_startup(
            startup_choice(remembered_root(), default_root, persist),
            Duration::from_secs(60),
            ctx,
        )
    }

    /// Opens `root` (not created when missing) without remembering it:
    /// `vault.json` is never written. For `TAPESTRY_VAULT` runs.
    pub fn start_at(root: PathBuf, ctx: egui::Context) -> Self {
        Self::start_startup(
            Startup::new(root, false).without_persisting(),
            Duration::from_secs(60),
            ctx,
        )
    }

    #[cfg(test)]
    fn start_with(
        root: PathBuf,
        create_if_missing: bool,
        fallback_interval: Duration,
        ctx: egui::Context,
    ) -> Self {
        // Tests never write vault.json, even into their throwaway state folder.
        Self::start_startup(
            Startup::new(root, create_if_missing).without_persisting(),
            fallback_interval,
            ctx,
        )
    }

    fn start_startup(startup: Startup, fallback_interval: Duration, ctx: egui::Context) -> Self {
        let (command_tx, command_rx) = mpsc::sync_channel(COMMAND_CAPACITY);
        let (write_tx, write_rx) = mpsc::channel();
        let (report_tx, report_rx) = mpsc::channel();
        let (watch_tx, watch_rx) = mpsc::channel();
        #[cfg(test)]
        let watch_messages = watch_tx.clone();
        let published = Arc::new(Mutex::new(VaultView {
            status: VaultStatus::Loading,
            snapshot: None,
        }));
        let worker_published = Arc::clone(&published);
        let settled = Arc::new(AtomicU64::new(0));
        let worker_settled = Arc::clone(&settled);
        let worker = thread::Builder::new()
            .name("tapestry-vault".into())
            .spawn(move || {
                run_worker(
                    startup,
                    command_rx,
                    Writes {
                        jobs: write_rx,
                        reports: report_tx,
                    },
                    watch_tx,
                    watch_rx,
                    worker_published,
                    worker_settled,
                    fallback_interval,
                    ctx,
                )
            })
            .expect("vault worker thread must start");
        Self {
            commands: command_tx,
            writes: write_tx,
            reports: report_rx,
            write_sent: AtomicU64::new(0),
            worker,
            published,
            sent: AtomicU64::new(0),
            settled,
            #[cfg(test)]
            watch_messages,
        }
    }

    /// What the worker last published. Once the worker has stopped (a
    /// panic), the last snapshot stays with an error saying so, rather than
    /// a shell that looks loaded but never refreshes.
    pub fn view(&self) -> VaultView {
        // A panic while holding the lock poisons it; what it holds is still
        // the last complete publish.
        let mut view = self
            .published
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if self.worker.is_finished() {
            view.status = VaultStatus::Error(WORKER_STOPPED.into());
        }
        view
    }

    /// A full command queue returns immediately so an egui frame never waits.
    /// A sent switch returns its ticket: it has settled once `settled()`
    /// reaches it.
    pub fn select_root(&self, path: PathBuf) -> Result<u64, SelectError> {
        self.commands
            .try_send(Command::SelectRoot {
                path,
                create_if_missing: false,
            })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => SelectError::Busy,
                mpsc::TrySendError::Disconnected(_) => SelectError::Stopped,
            })?;
        Ok(self.sent.fetch_add(1, Ordering::SeqCst) + 1)
    }

    /// How many folder switches the worker has finished. Read it before
    /// `view()`: a switch's result is published before it counts as settled.
    pub fn settled(&self) -> u64 {
        self.settled.load(Ordering::SeqCst)
    }

    pub fn request_rescan(&self) -> bool {
        self.commands.try_send(Command::Rescan).is_ok()
    }

    /// Queue a batch for the worker's Store and return its ticket at once.
    /// The queue is unbounded, so a write is never refused as busy; only a
    /// stopped worker refuses it. The batch's `WriteReport` arrives through
    /// `drain_reports` once the snapshot showing it is published.
    pub fn write(&self, cmds: Vec<VaultCmd>) -> Result<u64, SelectError> {
        self.send_job(None, cmds)
    }

    /// Like [`write`](Self::write), for the vault at `root` only: when
    /// another vault is active by the time the job runs, nothing is written
    /// and the report fails as Stopped.
    pub fn write_to(&self, root: &Path, cmds: Vec<VaultCmd>) -> Result<u64, SelectError> {
        self.send_job(Some(root.to_owned()), cmds)
    }

    fn send_job(&self, root: Option<PathBuf>, cmds: Vec<VaultCmd>) -> Result<u64, SelectError> {
        // VaultHost is not Sync (it owns the report Receiver), so one thread
        // takes tickets and sends: jobs reach the worker in ticket order.
        let ticket = self.write_sent.fetch_add(1, Ordering::SeqCst) + 1;
        self.writes
            .send(WriteJob { ticket, root, cmds })
            .map_err(|_| SelectError::Stopped)?;
        Ok(ticket)
    }

    /// Every write report that has arrived, in ticket order. Never waits.
    pub fn drain_reports(&self) -> Vec<WriteReport> {
        let mut reports = Vec::new();
        while let Ok(report) = self.reports.try_recv() {
            reports.push(report);
        }
        reports
    }

    #[cfg(test)]
    fn inject_watch_message(&self, message: WatchMsg) {
        self.watch_messages.send(message).unwrap();
    }
}

/// Load a local-only vault choice. The simulation's `--world` path is not read
/// here and cannot affect this default.
fn remembered_root() -> Remembered {
    match crate::ide::state_dir() {
        Some(dir) => read_remembered(&dir.join("vault.json")),
        None => Remembered::Missing,
    }
}

fn read_remembered(path: &Path) -> Remembered {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Remembered::Missing,
        Err(error) => return Remembered::Unusable(error.to_string()),
    };
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|value| value.get("root")?.as_str().map(PathBuf::from))
        .map_or_else(
            || Remembered::Unusable(format!("no vault root in {}", path.display())),
            Remembered::Root,
        )
}

/// `--make-world <vault> <dest.tp>`: a world made from a vault folder (which
/// is only read), remembered so the app opens it.
pub fn make_world(vault: &Path, dest: &Path) -> Result<(), String> {
    let name = dest.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    World::import_vault(vault, dest, &name, &device_id(), &world_cache())
        .map_err(|error| format!("Could not make a world at {}: {error}", dest.display()))?;
    remember_root(dest);
    Ok(())
}

/// `--open <folder or .tp>`: the app opens it from now on.
pub fn open_from_now_on(path: &Path) {
    remember_root(path);
}

/// The folder to remember for `active`: a world's package, not its mirror.
fn remembered_path(active: &ActiveVault) -> &Path {
    active.world.as_ref().map_or(&active.root, |w| w.root())
}

fn remember_root(root: &Path) {
    let text = serde_json::json!({ "root": root.to_string_lossy() }).to_string();
    crate::ide::save_state("vault.json", &text);
}

struct ActiveVault {
    /// The folder the Store works in: a world's mirror, when a world is open.
    root: PathBuf,
    store: Store,
    _watch: Watch,
    world: Option<World>,
    last_poll: Instant,
}

impl ActiveVault {
    /// Changes the app made take their way into the world.
    fn ingest(&mut self, outcome: &Outcome) {
        if let Some(world) = self.world.as_mut() {
            for file in &outcome.files {
                world.ingest(&file.rel, file.before.as_deref(), file.after.as_deref());
            }
        }
    }

    /// Notes changed outside the app (another program, or the world's own
    /// writes from other devices) go into the world.
    fn ingest_paths(&mut self, rels: &[String]) {
        let Some(world) = self.world.as_mut() else { return };
        for rel in rels.iter().filter(|r| scan::is_note_name(r)) {
            let text = std::fs::read_to_string(self.root.join(rel)).ok();
            world.ingest(rel, None, text.as_deref());
        }
    }

    fn save_world(&mut self) {
        if let Some(world) = self.world.as_mut()
            && let Err(error) = world.save()
        {
            eprintln!("tapestry: couldn't save the world: {error}");
        }
    }

    /// A body save the Store refused because the note changed since the
    /// editor read it: merged into the world, then written over what is
    /// there now.
    fn merge_body(&mut self, rel: &str, body: &str, base_hash: u64) -> Option<Result<Outcome, WriteError>> {
        let merged = self.world.as_mut()?.merge_body(rel, base_hash, body)?;
        let current = std::fs::read_to_string(self.root.join(rel)).ok()?;
        let start = tapestry_vault::frontmatter::body_start(&merged);
        Some(self.store.apply(VaultCmd::WriteBody {
            rel: rel.to_owned(),
            body: merged[start..].to_owned(),
            base_hash: tapestry_vault::layout::fnv1a64(current.as_bytes()),
        }))
    }
}

fn change_requires_refresh(change: Change) -> bool {
    matches!(change, Change::External | Change::Removed)
}

/// The paths that changed outside the Store.
fn classify_changed_paths(store: &mut Store, paths: &[String]) -> Vec<String> {
    paths.iter().filter(|path| change_requires_refresh(store.classify(path))).cloned().collect()
}

/// Which dismissed-ledger rule a command follows, read before the Store
/// takes it (research Pattern 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LedgerCmd {
    Dismiss,
    Restore,
    Other,
}

impl LedgerCmd {
    fn of(cmd: &VaultCmd) -> Self {
        match cmd {
            VaultCmd::CardDismissed { .. } => LedgerCmd::Dismiss,
            VaultCmd::Restore { .. } => LedgerCmd::Restore,
            _ => LedgerCmd::Other,
        }
    }
}

/// One change to `.tapestry/research/dismissed.jsonl`, by source key.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LedgerEdit {
    Append(String),
    Remove(String),
}

/// The ledger changes an applied command makes: a dismissed source card's
/// key is appended; a Restore that brings a source card back (undo of a
/// dismiss) removes its key, and one that sends it away again (redo)
/// appends it. Nothing else touches the ledger.
fn ledger_edits(kind: LedgerCmd, outcome: &Outcome) -> Vec<LedgerEdit> {
    let key = |text: &str| {
        let meta = tapestry_source_meta::read(text)?;
        Some(tapestry_source_meta::source_key(&meta)).filter(|k| !k.is_empty())
    };
    outcome
        .files
        .iter()
        .filter_map(|f| match (kind, f.before.as_deref(), f.after.as_deref()) {
            (LedgerCmd::Dismiss | LedgerCmd::Restore, Some(card), None) => key(card).map(LedgerEdit::Append),
            (LedgerCmd::Restore, None, Some(card)) => key(card).map(LedgerEdit::Remove),
            _ => None,
        })
        .collect()
}

/// Applies `edits` to the vault's ledger. An IO error is printed once and
/// fails nothing: the card is already trashed or restored.
fn apply_ledger(root: &Path, edits: Vec<LedgerEdit>) {
    for edit in edits {
        let done = match &edit {
            LedgerEdit::Append(key) => tapestry_research::dismissed::append(root, key),
            LedgerEdit::Remove(key) => tapestry_research::dismissed::remove(root, key),
        };
        if let Err(error) = done {
            eprintln!("tapestry: couldn't update the dismissed sources ledger ({edit:?}): {error}");
        }
    }
}

/// The worker's ends of the write queue and the report channel.
struct Writes {
    jobs: Receiver<WriteJob>,
    reports: mpsc::Sender<WriteReport>,
}

/// Apply every queued write batch in ticket order, publish one snapshot when
/// any of them wrote a file, then send the reports. A batch stops at its
/// first failing command; the commands before it stay applied. Each
/// applied command's dismissed-ledger edits land before the snapshot is
/// published, so research never sees a dismissed card gone but its key
/// missing (research Pitfall 3).
fn apply_queued_writes(
    writes: &Writes,
    active: &mut Option<ActiveVault>,
    published: &Arc<Mutex<VaultView>>,
    generation: &mut u64,
    ctx: &egui::Context,
) {
    let mut reports = Vec::new();
    let mut wrote = false;
    while let Ok(job) = writes.jobs.try_recv() {
        let mut report = WriteReport {
            ticket: job.ticket,
            outcomes: Vec::new(),
            failure: None,
        };
        match active.as_mut() {
            None => {
                report.failure = Some(WriteFailure {
                    index: 0,
                    kind: WriteFailureKind::Stopped,
                    message: NO_VAULT.into(),
                });
            }
            Some(active) if job.root.as_ref().is_some_and(|root| *root != active.root) => {
                report.failure = Some(WriteFailure {
                    index: 0,
                    kind: WriteFailureKind::Stopped,
                    message: OTHER_VAULT.into(),
                });
            }
            Some(active) => {
                for (index, cmd) in job.cmds.into_iter().enumerate() {
                    let ledger = LedgerCmd::of(&cmd);
                    let body = match &cmd {
                        VaultCmd::WriteBody { rel, body, base_hash } if active.world.is_some() => {
                            Some((rel.clone(), body.clone(), *base_hash))
                        }
                        _ => None,
                    };
                    let mut result = active.store.apply(cmd);
                    if let (Err(WriteError::Conflict { .. }), Some((rel, body, base))) = (&result, &body)
                        && let Some(merged) = active.merge_body(rel, body, *base)
                    {
                        result = merged;
                    }
                    match result {
                        Ok(outcome) => {
                            active.ingest(&outcome);
                            if let Some(error) = &outcome.journal_error {
                                eprintln!("tapestry: the change was made but not journaled: {error}");
                            }
                            apply_ledger(&active.root, ledger_edits(ledger, &outcome));
                            wrote |= !outcome.files.is_empty();
                            report.outcomes.push(outcome);
                        }
                        Err(error) => {
                            report.failure = Some(WriteFailure {
                                index,
                                kind: failure_kind(&error),
                                message: error.to_string(),
                            });
                            break;
                        }
                    }
                }
            }
        }
        reports.push(report);
    }
    if reports.is_empty() {
        return;
    }
    if let Some(active) = active.as_mut() {
        active.save_world();
    }
    if wrote && let Some(active) = active.as_ref() {
        match build_snapshot(&active.root, generation) {
            Ok(snapshot) => publish(published, VaultStatus::Ready, Some(snapshot)),
            Err(error) => publish_error_keep_snapshot(published, error),
        }
    }
    for report in reports {
        let _ = writes.reports.send(report);
    }
    ctx.request_repaint();
}

fn run_worker(
    startup: Startup,
    commands: Receiver<Command>,
    writes: Writes,
    watch_tx: mpsc::Sender<WatchMsg>,
    watch_rx: Receiver<WatchMsg>,
    published: Arc<Mutex<VaultView>>,
    settled: Arc<AtomicU64>,
    fallback_interval: Duration,
    ctx: egui::Context,
) {
    // Every snapshot this worker publishes takes the next generation, so
    // generations strictly increase across opens, switches and refreshes.
    let mut generation = 0u64;
    let mut active = open_initial(&startup, &watch_tx, &published, &mut generation);
    ctx.request_repaint();
    let mut last_rescan = Instant::now();

    loop {
        // Writes first: the poll below bounds how long a write waits.
        apply_queued_writes(&writes, &mut active, &published, &mut generation, &ctx);
        match commands.recv_timeout(POLL_INTERVAL) {
            Ok(Command::SelectRoot {
                path,
                create_if_missing,
            }) => {
                // Open the replacement first and swap only when it opened:
                // a failed switch leaves the current vault, its Store, and
                // its watcher live, so the snapshot still on screen keeps
                // refreshing. Both watchers live on this thread, so the swap
                // is as serialized as dropping first.
                match open_vault(&path, create_if_missing, &watch_tx, &mut generation) {
                    Ok((replacement, snapshot)) => {
                        // Dropping the old ActiveVault drops its watcher.
                        active = Some(replacement);
                        // Paths the old watcher queued belong to the old root.
                        while watch_rx.try_recv().is_ok() {}
                        if startup.persist
                            && let Some(active) = active.as_ref()
                        {
                            remember_root(remembered_path(active));
                        }
                        publish(&published, VaultStatus::Ready, Some(snapshot));
                        ctx.request_repaint();
                    }
                    Err(error) => {
                        publish_error_keep_snapshot(&published, error);
                        ctx.request_repaint();
                    }
                }
                // Counted only once its result is published.
                settled.fetch_add(1, Ordering::SeqCst);
                last_rescan = Instant::now();
            }
            #[cfg(test)]
            Ok(Command::Panic) => panic!("vault worker test panic"),
            Ok(Command::Rescan) => {
                if let Some(active) = active.as_mut() {
                    refresh_and_repaint(active, &published, &mut generation, &ctx);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }

        let mut rescan = false;
        let mut changed_paths = Vec::new();
        loop {
            match watch_rx.try_recv() {
                Ok(WatchMsg::Changed(paths)) => changed_paths.extend(paths),
                Ok(WatchMsg::Rescan | WatchMsg::Error(_)) => rescan = true,
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        if let Some(active) = active.as_mut()
            && active.world.is_some()
            && active.last_poll.elapsed() >= WORLD_POLL
        {
            active.last_poll = Instant::now();
            if let Some(world) = active.world.as_mut() {
                changed_paths.extend(world.poll());
            }
            active.save_world();
        }
        if let Some(active) = active.as_mut() {
            let external_paths = classify_changed_paths(&mut active.store, &changed_paths);
            active.ingest_paths(&external_paths);
            active.save_world();
            let external = !external_paths.is_empty();
            if external {
                // Classification already updated Store's known hash; rescan
                // now only advances its stat baseline, while this known
                // external change triggers the immutable snapshot rebuild.
                let _ = active.store.rescan();
                match build_snapshot(&active.root, &mut generation) {
                    Ok(snapshot) => publish(&published, VaultStatus::Ready, Some(snapshot)),
                    Err(error) => publish_error_keep_snapshot(&published, error),
                }
                ctx.request_repaint();
                last_rescan = Instant::now();
            } else if rescan || last_rescan.elapsed() >= fallback_interval {
                refresh_and_repaint(active, &published, &mut generation, &ctx);
                last_rescan = Instant::now();
            }
        }
    }
}

/// Open the startup folder, or the fallback when it can't be opened. The
/// fallback shows with the first folder's error, and isn't remembered.
fn open_initial(
    startup: &Startup,
    watch_tx: &mpsc::Sender<WatchMsg>,
    published: &Arc<Mutex<VaultView>>,
    generation: &mut u64,
) -> Option<ActiveVault> {
    let error = match open_vault(&startup.root, startup.create_if_missing, watch_tx, generation) {
        Ok((active, snapshot)) => {
            if startup.remember_initial {
                remember_root(remembered_path(&active));
            }
            publish(published, VaultStatus::Ready, Some(snapshot));
            return Some(active);
        }
        Err(error) => error,
    };
    if let Some(fallback) = &startup.fallback
        && let Ok((active, snapshot)) = open_vault(fallback, true, watch_tx, generation)
    {
        let status = VaultStatus::Error(format!("{error}. Showing the default vault instead."));
        publish(published, status, Some(snapshot));
        return Some(active);
    }
    publish(published, VaultStatus::Error(error), None);
    None
}

fn open_vault(
    path: &Path,
    create_if_missing: bool,
    watch_tx: &mpsc::Sender<WatchMsg>,
    generation: &mut u64,
) -> Result<(ActiveVault, VaultSnapshot), String> {
    let mut world = None;
    if tapestry_world::is_world(path) {
        if create_if_missing && !path.exists() {
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            World::create(path, &name)
                .map_err(|error| format!("Could not create world {}: {error}", path.display()))?;
        }
        let opened = World::open(path, &device_id(), &world_cache())
            .map_err(|error| format!("Could not open world {}: {error}", path.display()))?;
        world = Some(opened);
    } else if create_if_missing {
        std::fs::create_dir_all(path).map_err(|error| {
            format!("Could not create vault folder {}: {error}", path.display())
        })?;
    }
    // Tests share one process: a world opened by one would change how
    // another's editor treats a save.
    #[cfg(not(test))]
    WORLD_OPEN.store(world.is_some(), Ordering::Relaxed);
    let folder = world.as_ref().map_or(path, |w| w.mirror());
    let root = folder
        .canonicalize()
        .map_err(|error| format!("Could not open vault folder {}: {error}", folder.display()))?;
    let store = Store::open(&root)
        .map_err(|error| format!("Could not open vault folder {}: {error}", root.display()))?;
    let watch = Watch::start(&root, watch_tx.clone())
        .map_err(|error| format!("Could not watch vault folder {}: {error}", root.display()))?;
    let mut active = ActiveVault {
        root,
        store,
        _watch: watch,
        world,
        last_poll: Instant::now(),
    };
    let scan = scan::scan(&active.root).map_err(|error| {
        format!(
            "Could not read vault folder {}: {error}",
            active.root.display()
        )
    })?;
    active.store.seed_known(&scan);
    Ok((active, snapshot_of(&scan, generation)))
}

/// The index for `scan`, stamped with the next generation before it is
/// shared.
fn snapshot_of(scan: &scan::Scan, generation: &mut u64) -> VaultSnapshot {
    let mut index = VaultIndex::build(scan);
    *generation += 1;
    index.generation = *generation;
    VaultSnapshot {
        root: scan.root.clone(),
        index: Arc::new(index),
    }
}

fn build_snapshot(root: &Path, generation: &mut u64) -> Result<VaultSnapshot, String> {
    let scan = scan::scan(root)
        .map_err(|error| format!("Could not read vault folder {}: {error}", root.display()))?;
    Ok(snapshot_of(&scan, generation))
}

fn refresh_if_changed(
    active: &mut ActiveVault,
    published: &Arc<Mutex<VaultView>>,
    generation: &mut u64,
) {
    let changed = match active.store.rescan() {
        Ok(changes) => {
            let outside: Vec<String> = changes
                .into_iter()
                .filter(|(_, change)| matches!(change, Change::External | Change::Removed))
                .map(|(rel, _)| rel)
                .collect();
            active.ingest_paths(&outside);
            active.save_world();
            !outside.is_empty()
        }
        Err(error) => {
            publish_error_keep_snapshot(
                published,
                format!(
                    "Could not rescan vault folder {}: {error}",
                    active.root.display()
                ),
            );
            return;
        }
    };
    // Store's stat baseline holds notes only, so a folder made, renamed, or
    // removed outside the app is found by comparing the folder set.
    if changed || folders_changed(&active.root, published) {
        match build_snapshot(&active.root, generation) {
            Ok(snapshot) => publish(published, VaultStatus::Ready, Some(snapshot)),
            Err(error) => publish_error_keep_snapshot(published, error),
        }
    } else {
        // A rescan that worked shows the vault is readable again: an error
        // left by an earlier failed rescan clears even when no note changed.
        clear_error(published);
    }
}

/// Whether the vault's folders differ from the published snapshot's. The
/// walk reads metadata only: no note is read past an empty one.
fn folders_changed(root: &Path, published: &Arc<Mutex<VaultView>>) -> bool {
    let options = scan::ScanOptions {
        max_note_bytes: 0,
        ..scan::ScanOptions::default()
    };
    let Ok(fresh) = scan::scan_with(root, &options) else {
        return false;
    };
    let Ok(current) = published.lock() else {
        return false;
    };
    current
        .snapshot
        .as_ref()
        .is_some_and(|snapshot| !snapshot.index.folders.keys().eq(fresh.folders.iter()))
}

/// Refresh, and repaint when what the UI shows changed: a new snapshot or a
/// new status.
fn refresh_and_repaint(
    active: &mut ActiveVault,
    published: &Arc<Mutex<VaultView>>,
    generation: &mut u64,
    ctx: &egui::Context,
) {
    let before = view_signature(published);
    refresh_if_changed(active, published, generation);
    if view_signature(published) != before {
        ctx.request_repaint();
    }
}

fn clear_error(published: &Arc<Mutex<VaultView>>) {
    if let Ok(mut current) = published.lock()
        && matches!(current.status, VaultStatus::Error(_))
    {
        current.status = VaultStatus::Ready;
    }
}

fn publish(
    published: &Arc<Mutex<VaultView>>,
    status: VaultStatus,
    snapshot: Option<VaultSnapshot>,
) {
    if let Ok(mut current) = published.lock() {
        current.status = status;
        if snapshot.is_some() {
            current.snapshot = snapshot;
        }
    }
}

fn publish_error_keep_snapshot(published: &Arc<Mutex<VaultView>>, error: String) {
    if let Ok(mut current) = published.lock() {
        current.status = VaultStatus::Error(error);
    }
}

/// The published snapshot's identity and the status, to tell whether a
/// refresh changed anything the UI shows.
fn view_signature(published: &Arc<Mutex<VaultView>>) -> Option<(Option<usize>, VaultStatus)> {
    let current = published.lock().ok()?;
    let generation = current
        .snapshot
        .as_ref()
        .map(|snapshot| Arc::as_ptr(&snapshot.index) as usize);
    Some((generation, current.status.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tapestry-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn wait_for(host: &VaultHost, mut ready: impl FnMut(&VaultView) -> bool) -> VaultView {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let view = host.view();
            if ready(&view) {
                return view;
            }
            assert!(
                Instant::now() < deadline,
                "vault worker did not reach state: {:?}",
                view.status
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_for_reports(host: &VaultHost, count: usize) -> Vec<WriteReport> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut reports = Vec::new();
        while reports.len() < count {
            reports.extend(host.drain_reports());
            assert!(
                Instant::now() < deadline,
                "only {} of {count} write reports arrived",
                reports.len()
            );
            thread::sleep(Duration::from_millis(2));
        }
        reports
    }

    fn layout(rel: &str, x: f64, y: f64) -> VaultCmd {
        VaultCmd::SetLayout {
            rel: rel.into(),
            patch: tapestry_vault::LayoutPatch {
                x: Some(x),
                y: Some(y),
                ..Default::default()
            },
        }
    }

    fn host_with_note(label: &str, text: &str) -> (PathBuf, VaultHost, VaultView) {
        let root = temp_root(label);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("note.md"), text).unwrap();
        let host = VaultHost::start_with(
            root.clone(),
            false,
            Duration::from_secs(60),
            egui::Context::default(),
        );
        let view = wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        (root, host, view)
    }

    fn finish(root: PathBuf, host: VaultHost) {
        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_world_opens_as_its_mirror_and_trades_notes_with_another_device() {
        let base = temp_root("world");
        let package = base.join("Shared.tp");
        tapestry_world::World::create(&package, "Shared").unwrap();
        let host = VaultHost::start_with(package.clone(), false, Duration::from_secs(60), egui::Context::default());
        let view = wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        let mirror = view.snapshot.unwrap().root;
        assert!(mirror.starts_with(world_cache().canonicalize().unwrap()), "{}", mirror.display());

        // A note made in the app reaches the package...
        host.write_to(&mirror, vec![VaultCmd::CreateNote { rel: "Plan.md".into(), body: "one\ntwo\n".into() }])
            .unwrap();
        assert!(wait_for_reports(&host, 1)[0].failure.is_none());
        let mut other = tapestry_world::World::open(&package, "other", &base.join("other-cache")).unwrap();
        let plan = std::fs::read_to_string(other.mirror().join("Plan.md")).unwrap();
        assert!(plan.ends_with("one\ntwo\n"), "{plan:?}");
        let read_by_editor = view_note(&host, "Plan.md");

        // ...another device adds a line, and it shows up here...
        let edited = plan.replace("one\n", "zero\none\n");
        std::fs::write(other.mirror().join("Plan.md"), &edited).unwrap();
        other.ingest("Plan.md", Some(&plan), Some(&edited));
        other.save().unwrap();
        wait_for(&host, |v| v.snapshot.as_ref().is_some_and(|s| s.index.notes["Plan.md"].text.contains("zero")));

        // ...and a save typed over the older text merges with it.
        host.write_to(
            &mirror,
            vec![VaultCmd::WriteBody {
                rel: "Plan.md".into(),
                body: "one\ntwo\nthree\n".into(),
                base_hash: tapestry_vault::layout::fnv1a64(read_by_editor.as_bytes()),
            }],
        )
        .unwrap();
        let report = wait_for_reports(&host, 1).remove(0);
        assert!(report.failure.is_none(), "{:?}", report.failure);
        let after = report.outcomes[0].files[0].after.clone().unwrap();
        assert!(after.ends_with("zero\none\ntwo\nthree\n"), "{after:?}");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            other.poll();
            let text = std::fs::read_to_string(other.mirror().join("Plan.md")).unwrap();
            if text.ends_with("zero\none\ntwo\nthree\n") {
                break;
            }
            assert!(Instant::now() < deadline, "{text:?}");
            thread::sleep(Duration::from_millis(50));
        }
        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(base).unwrap();
    }

    fn view_note(host: &VaultHost, rel: &str) -> String {
        wait_for(host, |v| v.snapshot.as_ref().is_some_and(|s| s.index.notes.contains_key(rel)))
            .snapshot
            .unwrap()
            .index
            .notes[rel]
            .text
            .to_string()
    }

    #[test]
    fn write_applies_publishes_a_new_generation_and_reports() {
        let (root, host, view) = host_with_note("write-applies", "hello\n");
        let g0 = view.snapshot.unwrap().index.generation;

        let sent = Instant::now();
        assert_eq!(host.write(vec![layout("note.md", 40.0, 80.0)]), Ok(1));
        let reports = wait_for_reports(&host, 1);
        eprintln!("write-to-report latency: {:?}", sent.elapsed());
        let after = std::fs::read_to_string(root.join("note.md")).unwrap();
        assert_eq!(reports.len(), 1);
        let report = &reports[0];
        assert_eq!(report.ticket, 1);
        assert_eq!(report.failure, None);
        assert_eq!(
            report.outcomes[0].files,
            vec![FileChange {
                rel: "note.md".into(),
                before: Some("hello\n".into()),
                after: Some(after),
            }]
        );
        // Published before the report was sent: no waiting, no watcher.
        let snapshot = host.view().snapshot.unwrap();
        assert!(snapshot.index.generation > g0);
        assert_eq!(
            snapshot.index.notes["note.md"].rect,
            Some(tapestry_vault::layout::Rect {
                x: 40.0,
                y: 80.0,
                w: 230.0,
                h: 150.0
            })
        );
        finish(root, host);
    }

    #[test]
    fn write_failures_are_reported_by_ticket_and_keep_the_snapshot() {
        let (root, host, _) = host_with_note("write-failures", "hello\n");

        let exists = host
            .write(vec![VaultCmd::CreateNote {
                rel: "note.md".into(),
                body: "again\n".into(),
            }])
            .unwrap();
        let report = wait_for_reports(&host, 1).remove(0);
        assert_eq!(report.ticket, exists);
        assert!(report.outcomes.is_empty());
        let failure = report.failure.unwrap();
        assert_eq!((failure.index, failure.kind), (0, WriteFailureKind::Exists));
        assert!(!failure.message.is_empty());

        let batch = host
            .write(vec![
                layout("note.md", 12.0, 34.0),
                VaultCmd::RemoveLink {
                    rel: "note.md".into(),
                    span: 0..2,
                    base_hash: 1,
                },
            ])
            .unwrap();
        let report = wait_for_reports(&host, 1).remove(0);
        assert_eq!(report.ticket, batch);
        assert_eq!(report.outcomes.len(), 1);
        let failure = report.failure.unwrap();
        assert_eq!((failure.index, failure.kind), (1, WriteFailureKind::Conflict));
        let rect = host.view().snapshot.unwrap().index.notes["note.md"].rect;
        assert_eq!(rect.map(|r| (r.x, r.y)), Some((12.0, 34.0)));
        finish(root, host);
    }

    #[test]
    fn write_queue_never_reports_busy() {
        let (root, host, _) = host_with_note("write-queue", "hello\n");
        for i in 1..=200u64 {
            let x = if i % 2 == 0 { 10.0 } else { 20.0 };
            assert_eq!(host.write(vec![layout("note.md", x, 0.0)]), Ok(i));
        }
        let reports = wait_for_reports(&host, 200);
        let tickets: Vec<u64> = reports.iter().map(|report| report.ticket).collect();
        assert_eq!(tickets, (1..=200).collect::<Vec<_>>());
        assert!(reports.iter().all(|report| report.failure.is_none()));
        let rect = host.view().snapshot.unwrap().index.notes["note.md"].rect;
        assert_eq!(rect.map(|r| r.x), Some(10.0));
        finish(root, host);
    }

    #[test]
    fn write_restore_reports_files_for_undo() {
        let (root, host, _) = host_with_note("write-restore", "hello\n");
        host.write(vec![layout("note.md", 7.0, 9.0)]).unwrap();
        let moved = wait_for_reports(&host, 1).remove(0);
        let change = moved.outcomes[0].files[0].clone();

        // Undo: put the before text back, guarded by the after text's hash.
        let undo = VaultCmd::Restore {
            files: vec![tapestry_vault::RestoreFile {
                rel: change.rel.clone(),
                expect: change
                    .after
                    .as_deref()
                    .map(|text| tapestry_vault::layout::fnv1a64(text.as_bytes())),
                text: change.before.clone(),
            }],
        };
        let ticket = host.write(vec![undo]).unwrap();
        let report = wait_for_reports(&host, 1).remove(0);
        assert_eq!(report.ticket, ticket);
        assert_eq!(report.failure, None);
        assert_eq!(
            report.outcomes[0].files,
            vec![FileChange {
                rel: "note.md".into(),
                before: change.after.clone(),
                after: change.before.clone(),
            }]
        );
        assert_eq!(
            std::fs::read_to_string(root.join("note.md")).unwrap(),
            "hello\n"
        );
        assert_eq!(host.view().snapshot.unwrap().index.notes["note.md"].rect, None);
        finish(root, host);
    }

    fn spring_card() -> (String, String) {
        let rel = "Topic/Spring embedder.md";
        let text = std::fs::read_to_string(crate::space::test_support::research_fixture_root().join(rel)).unwrap();
        let key = tapestry_source_meta::source_key(&tapestry_source_meta::read(&text).unwrap());
        (text, key)
    }

    fn files(files: Vec<FileChange>) -> Outcome {
        Outcome {
            files,
            ..Default::default()
        }
    }

    #[test]
    fn ledger_edits_follow_the_command() {
        let (card, key) = spring_card();
        let rel = "Topic/Spring embedder.md";
        let change = |before: Option<&str>, after: Option<&str>| FileChange {
            rel: rel.into(),
            before: before.map(str::to_owned),
            after: after.map(str::to_owned),
        };
        let trashed = files(vec![change(Some(&card), None)]);
        let back = files(vec![change(None, Some(&card))]);
        assert_eq!(ledger_edits(LedgerCmd::Dismiss, &trashed), vec![LedgerEdit::Append(key.clone())]);
        assert_eq!(ledger_edits(LedgerCmd::Restore, &back), vec![LedgerEdit::Remove(key.clone())]);
        assert_eq!(ledger_edits(LedgerCmd::Restore, &trashed), vec![LedgerEdit::Append(key)]);
        // A note that is not a source card, a keep's rewrite and anything
        // else leave the ledger alone.
        let plain = FileChange {
            rel: "Topic/Graphs.md".into(),
            before: None,
            after: Some("# Graphs\n".into()),
        };
        assert_eq!(ledger_edits(LedgerCmd::Restore, &files(vec![plain])), vec![]);
        let kept = card.replace("suggested: true", "suggested: false");
        assert_eq!(ledger_edits(LedgerCmd::Restore, &files(vec![change(Some(&card), Some(&kept))])), vec![]);
        assert_eq!(ledger_edits(LedgerCmd::Other, &back), vec![]);
        assert_eq!(ledger_edits(LedgerCmd::Other, &trashed), vec![]);
        assert_eq!(LedgerCmd::of(&VaultCmd::CreateNote { rel: rel.into(), body: card }), LedgerCmd::Other);
        assert_eq!(LedgerCmd::of(&VaultCmd::CardDismissed { rel: rel.into(), base_hash: None }), LedgerCmd::Dismiss);
        assert_eq!(LedgerCmd::of(&VaultCmd::Restore { files: Vec::new() }), LedgerCmd::Restore);
    }

    #[test]
    fn dismiss_ledger() {
        use tapestry_research::dismissed;
        let root = crate::space::test_support::temp_research_vault("dismiss-ledger");
        let host = VaultHost::start_with(root.clone(), false, Duration::from_secs(60), egui::Context::default());
        let rel = "Topic/Spring embedder.md";
        wait_for(&host, |v| v.snapshot.as_ref().is_some_and(|s| s.index.notes.contains_key(rel)));
        let (card, key) = spring_card();
        assert!(!dismissed::load(&root).contains(&key));
        let hash = tapestry_vault::layout::fnv1a64(card.as_bytes());
        host.write(vec![VaultCmd::CardDismissed { rel: rel.into(), base_hash: Some(hash) }]).unwrap();
        // The first snapshot without the card already finds its key.
        wait_for(&host, |v| {
            let gone = v.snapshot.as_ref().is_some_and(|s| !s.index.notes.contains_key(rel));
            if gone {
                assert!(dismissed::load(&root).contains(&key), "published before the ledger was written");
            }
            gone
        });
        let report = wait_for_reports(&host, 1).remove(0);
        assert_eq!(report.failure, None);
        let change = report.outcomes[0].files[0].clone();
        assert_eq!((change.before.as_deref(), change.after.as_deref()), (Some(card.as_str()), None));

        // Undo brings the card back and takes its key out; redo puts it back.
        let restore = |text: Option<String>, expect: Option<u64>| VaultCmd::Restore {
            files: vec![tapestry_vault::RestoreFile { rel: rel.into(), expect, text }],
        };
        host.write(vec![restore(change.before.clone(), None)]).unwrap();
        assert_eq!(wait_for_reports(&host, 1).remove(0).failure, None);
        assert_eq!(std::fs::read_to_string(root.join(rel)).unwrap(), card);
        assert!(!dismissed::load(&root).contains(&key), "undo removes the key");
        host.write(vec![restore(None, Some(hash))]).unwrap();
        assert_eq!(wait_for_reports(&host, 1).remove(0).failure, None);
        assert!(!root.join(rel).exists());
        assert!(dismissed::load(&root).contains(&key), "redo appends it again");
        finish(root, host);
    }

    #[test]
    fn failure_kinds_map_every_store_error() {
        use WriteFailureKind::*;
        let cases = [
            (WriteError::Conflict { rel: "a.md".into() }, Conflict),
            (WriteError::Exists("a.md".into()), Exists),
            (WriteError::NotFound("a.md".into()), NotFound),
            (WriteError::SameNote, LinkRefused),
            (WriteError::NoLinkAt { rel: "a.md".into() }, LinkRefused),
            (
                WriteError::Link(tapestry_vault::links::LinkError::EmptyDescription),
                LinkRefused,
            ),
            (
                WriteError::Block(tapestry_vault::blocks::BlockError::Heading),
                LinkRefused,
            ),
            (WriteError::Io(std::io::Error::other("disk")), Failed),
            (WriteError::BadPath("..".into()), Failed),
            (WriteError::Symlink("a.md".into()), Failed),
        ];
        for (error, kind) in cases {
            assert_eq!(failure_kind(&error), kind, "{error}");
        }
    }

    #[test]
    fn shell_boot_to_snapshot() {
        let root = temp_root("shell-boot");
        let _ = std::fs::remove_dir_all(&root);
        let host = VaultHost::start_with(
            root.clone(),
            true,
            Duration::from_secs(60),
            egui::Context::default(),
        );
        let view = wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        let snapshot = view.snapshot.expect("ready host publishes a snapshot");
        assert_eq!(snapshot.root, root.canonicalize().unwrap());
        assert!(snapshot.index.notes.is_empty());
        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_prefers_the_remembered_vault_and_falls_back_to_the_default() {
        let default = PathBuf::from("/repo/world/vault");
        let remembered =
            startup_choice(Remembered::Root("/notes".into()), default.clone(), true);
        assert_eq!(remembered.root, PathBuf::from("/notes"));
        assert!(!remembered.create_if_missing);
        assert_eq!(remembered.fallback, Some(default.clone()));
        let fresh = startup_choice(Remembered::Missing, default.clone(), true);
        assert_eq!(fresh, Startup::new(default.clone(), true));
        // A truncated or malformed vault.json is never written over.
        let unusable =
            startup_choice(Remembered::Unusable("truncated".into()), default.clone(), true);
        assert_eq!(unusable.root, default);
        assert!(!unusable.remember_initial);
    }

    #[test]
    fn fresh_and_screenshot_runs_never_remember_a_vault() {
        let default = PathBuf::from("/repo/world/vault");
        for remembered in [Remembered::Missing, Remembered::Root("/notes".into())] {
            let startup = startup_choice(remembered, default.clone(), false);
            assert!(!startup.persist && !startup.remember_initial, "{startup:?}");
        }

        // A non-persisting host opens and switches vaults without writing
        // vault.json. No test persists, so the test state folder has none.
        let first = temp_root("no-persist-a");
        let second = temp_root("no-persist-b");
        std::fs::create_dir_all(&second).unwrap();
        let host = VaultHost::start_startup(
            startup_choice(Remembered::Missing, first.clone(), false),
            Duration::from_secs(60),
            egui::Context::default(),
        );
        wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        let ticket = host.select_root(second.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while host.settled() < ticket {
            assert!(Instant::now() < deadline, "the switch never settled");
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(host.view().snapshot.unwrap().root, second.canonicalize().unwrap());
        let vault_json = crate::ide::state_dir().unwrap().join("vault.json");
        assert!(!vault_json.exists(), "{} was written", vault_json.display());

        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(first).unwrap();
        std::fs::remove_dir_all(second).unwrap();
    }

    #[test]
    fn start_at_opens_a_folder_without_remembering_it() {
        let root = temp_root("start-at");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("note.md"), "hello\n").unwrap();
        let vault_json = crate::ide::state_dir().unwrap().join("vault.json");
        let before = std::fs::read(&vault_json).ok();
        let host = VaultHost::start_at(root.clone(), egui::Context::default());
        let view = wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        let snapshot = view.snapshot.expect("a ready snapshot");
        assert_eq!(snapshot.root, root.canonicalize().unwrap());
        assert!(snapshot.index.notes.contains_key("note.md"));
        assert_eq!(
            std::fs::read(&vault_json).ok(),
            before,
            "{} was written",
            vault_json.display()
        );
        finish(root, host);
    }

    #[test]
    fn vault_json_missing_is_told_apart_from_malformed() {
        let dir = temp_root("vault-json");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("vault.json");
        assert_eq!(read_remembered(&file), Remembered::Missing);
        std::fs::write(&file, r#"{"root":"/no"#).unwrap();
        assert!(matches!(read_remembered(&file), Remembered::Unusable(_)));
        std::fs::write(&file, r#"{"other":1}"#).unwrap();
        assert!(matches!(read_remembered(&file), Remembered::Unusable(_)));
        std::fs::write(&file, r#"{"root":"/notes"}"#).unwrap();
        assert_eq!(read_remembered(&file), Remembered::Root("/notes".into()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_remembered_vault_opens_the_default_with_the_error() {
        let missing = temp_root("remembered-gone");
        let default = temp_root("default-vault");
        let host = VaultHost::start_startup(
            Startup {
                fallback: Some(default.clone()),
                remember_initial: false,
                ..Startup::new(missing.clone(), false)
            },
            Duration::from_secs(60),
            egui::Context::default(),
        );
        let view = wait_for(&host, |view| view.snapshot.is_some());
        assert!(matches!(view.status, VaultStatus::Error(_)));
        assert_eq!(view.snapshot.unwrap().root, default.canonicalize().unwrap());
        assert!(!missing.exists(), "the remembered folder is never created");

        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(default).unwrap();
    }

    #[test]
    fn own_write_hash_classification_does_not_request_refresh() {
        let root = temp_root("own-echo");
        std::fs::create_dir_all(&root).unwrap();
        let mut store = Store::open(&root).unwrap();
        store
            .apply(tapestry_vault::VaultCmd::CreateNote {
                rel: "own.md".into(),
                body: "Written by this app.\n".into(),
            })
            .unwrap();

        assert_eq!(store.classify("own.md"), Change::OwnEcho);
        assert!(classify_changed_paths(&mut store, &["own.md".into()]).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn external_change_and_removal_publish_fresh_snapshots() {
        let root = temp_root("external-refresh");
        std::fs::create_dir_all(&root).unwrap();
        let note = root.join("note.md");
        std::fs::write(&note, "before\n").unwrap();
        let host = VaultHost::start_with(
            root.clone(),
            false,
            Duration::from_secs(60),
            egui::Context::default(),
        );
        let initial = wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        let first = initial.snapshot.unwrap();
        assert!(first.index.notes.contains_key("note.md"));

        std::fs::write(&note, "after\n").unwrap();
        assert!(host.request_rescan());
        let updated = wait_for(&host, |view| {
            view.snapshot
                .as_ref()
                .is_some_and(|snapshot| !Arc::ptr_eq(&snapshot.index, &first.index))
        });
        let second = updated.snapshot.unwrap();
        assert_ne!(
            second.index.notes["note.md"].hash,
            first.index.notes["note.md"].hash
        );

        std::fs::remove_file(&note).unwrap();
        assert!(host.request_rescan());
        let removed = wait_for(&host, |view| {
            view.snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.index.notes.contains_key("note.md"))
        });
        assert!(
            !removed
                .snapshot
                .unwrap()
                .index
                .notes
                .contains_key("note.md")
        );
        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_root_switch_keeps_last_snapshot_and_does_not_create_folder() {
        let root = temp_root("switch-source");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("keep.md"), "still here\n").unwrap();
        let host = VaultHost::start_with(
            root.clone(),
            false,
            Duration::from_secs(60),
            egui::Context::default(),
        );
        let ready = wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        let original = ready.snapshot.unwrap();

        let invalid = temp_root("missing-vault");
        let ticket = host.select_root(invalid.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while host.settled() < ticket {
            assert!(Instant::now() < deadline, "the switch never settled");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(host.view().status, VaultStatus::Error(_)));
        let failed = wait_for(&host, |view| matches!(view.status, VaultStatus::Error(_)));
        let retained = failed.snapshot.unwrap();
        assert!(Arc::ptr_eq(&retained.index, &original.index));
        assert_eq!(retained.root, original.root);
        assert!(
            !invalid.exists(),
            "opening a selected folder must not create it"
        );

        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// WR-08: a write made for vault A that runs after the switch to vault
    /// B is refused as Stopped and creates nothing in B.
    #[test]
    fn a_write_for_the_old_vault_never_lands_in_the_new_one() {
        let one = temp_root("write-root-one");
        let two = temp_root("write-root-two");
        for root in [&one, &two] {
            std::fs::create_dir_all(root.join("Topic")).unwrap();
        }
        let host = VaultHost::start_with(one.clone(), false, Duration::from_secs(60), egui::Context::default());
        let first = wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        let old_root = first.snapshot.unwrap().root;
        let ticket = host.select_root(two.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while host.settled() < ticket {
            assert!(Instant::now() < deadline, "the switch never settled");
            thread::sleep(Duration::from_millis(10));
        }
        let create = || VaultCmd::CreateNote { rel: "Topic/Card.md".into(), body: "x\n".into() };
        host.write_to(&old_root, vec![create()]).unwrap();
        let reports = wait_for_reports(&host, 1);
        assert!(
            matches!(&reports[0].failure, Some(f) if f.kind == WriteFailureKind::Stopped),
            "{reports:?}"
        );
        assert!(!two.join("Topic/Card.md").exists() && !one.join("Topic/Card.md").exists());

        // A write for the vault that is open still lands.
        let new_root = two.canonicalize().unwrap();
        host.write_to(&new_root, vec![create()]).unwrap();
        let reports = wait_for_reports(&host, 1);
        assert_eq!(reports[0].failure, None, "{reports:?}");
        assert!(two.join("Topic/Card.md").exists());

        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        let _ = std::fs::remove_dir_all(one);
        let _ = std::fs::remove_dir_all(two);
    }

    #[test]
    fn failed_root_switch_keeps_the_original_vault_refreshing() {
        let root = temp_root("switch-still-live");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("keep.md"), "still here\n").unwrap();
        let host = VaultHost::start_with(
            root.clone(),
            false,
            Duration::from_secs(60),
            egui::Context::default(),
        );
        wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));

        assert!(host.select_root(temp_root("missing-vault-live")).is_ok());
        wait_for(&host, |view| matches!(view.status, VaultStatus::Error(_)));

        // The vault still on screen keeps its Store: an outside change to
        // it shows up in a later snapshot.
        std::fs::write(root.join("arrived.md"), "after the failed switch\n").unwrap();
        assert!(host.request_rescan());
        let refreshed = wait_for(&host, |view| {
            view.snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.index.notes.contains_key("arrived.md"))
        });
        assert!(refreshed.snapshot.unwrap().index.notes.contains_key("keep.md"));

        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_working_rescan_clears_an_earlier_rescan_error() {
        let root = temp_root("rescan-error-clears");
        std::fs::create_dir_all(&root).unwrap();
        let host = VaultHost::start_with(
            root.clone(),
            false,
            Duration::from_secs(60),
            egui::Context::default(),
        );
        wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));

        // The folder goes away for a moment: the rescan fails.
        std::fs::remove_dir_all(&root).unwrap();
        assert!(host.request_rescan());
        let failed = wait_for(&host, |view| matches!(view.status, VaultStatus::Error(_)));
        assert!(failed.snapshot.is_some());

        // Back, with nothing changed in it: the next rescan clears the error.
        std::fs::create_dir_all(&root).unwrap();
        assert!(host.request_rescan());
        wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));

        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folder_only_changes_publish_fresh_snapshots() {
        let root = temp_root("folder-refresh");
        std::fs::create_dir_all(&root).unwrap();
        let host = VaultHost::start_with(
            root.clone(),
            false,
            Duration::from_secs(60),
            egui::Context::default(),
        );
        wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));

        std::fs::create_dir(root.join("made-outside")).unwrap();
        assert!(host.request_rescan());
        wait_for(&host, |view| {
            view.snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.index.folders.contains_key("made-outside"))
        });

        std::fs::remove_dir(root.join("made-outside")).unwrap();
        assert!(host.request_rescan());
        wait_for(&host, |view| {
            view.snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.index.folders.contains_key("made-outside"))
        });

        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_stopped_worker_is_reported_not_called_busy() {
        let root = temp_root("worker-stops");
        std::fs::create_dir_all(&root).unwrap();
        let host = VaultHost::start_with(
            root.clone(),
            false,
            Duration::from_secs(60),
            egui::Context::default(),
        );
        wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));

        host.commands.try_send(Command::Panic).unwrap();
        let stopped = wait_for(&host, |view| {
            matches!(&view.status, VaultStatus::Error(message) if message == WORKER_STOPPED)
        });
        assert!(stopped.snapshot.is_some(), "the last snapshot stays");
        assert_eq!(host.select_root(root.clone()), Err(SelectError::Stopped));

        drop(host);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn periodic_fallback_rescan_publishes_external_changes() {
        let root = temp_root("fallback-refresh");
        std::fs::create_dir_all(&root).unwrap();
        let host = VaultHost::start_with(
            root.clone(),
            false,
            Duration::from_millis(30),
            egui::Context::default(),
        );
        wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        let note = root.join("fallback.md");
        std::fs::write(&note, "arrived outside\n").unwrap();
        let refreshed = wait_for(&host, |view| {
            view.snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.index.notes.contains_key("fallback.md"))
        });
        assert!(
            refreshed
                .snapshot
                .unwrap()
                .index
                .notes
                .contains_key("fallback.md")
        );
        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn watcher_message_refreshes_through_the_worker_store() {
        let root = temp_root("watch-message");
        std::fs::create_dir_all(&root).unwrap();
        let note = root.join("changed.md");
        std::fs::write(&note, "initial\n").unwrap();
        let host = VaultHost::start_with(
            root.clone(),
            false,
            Duration::from_secs(60),
            egui::Context::default(),
        );
        let initial = wait_for(&host, |view| matches!(view.status, VaultStatus::Ready));
        let original = initial.snapshot.unwrap();

        std::fs::write(&note, "changed externally\n").unwrap();
        host.inject_watch_message(WatchMsg::Changed(vec!["changed.md".into()]));
        let refreshed = wait_for(&host, |view| {
            view.snapshot.as_ref().is_some_and(|snapshot| {
                !Arc::ptr_eq(&snapshot.index, &original.index)
                    && snapshot.index.notes["changed.md"].hash
                        != original.index.notes["changed.md"].hash
            })
        });
        assert!(
            refreshed
                .snapshot
                .unwrap()
                .index
                .notes
                .contains_key("changed.md")
        );

        drop(host);
        thread::sleep(POLL_INTERVAL + Duration::from_millis(20));
        std::fs::remove_dir_all(root).unwrap();
    }
}
