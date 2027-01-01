use crate::{
    ChangeSeq, ChangeSet, Changes, CommitError, Committed, ReadTx, Result, StoreError, WriteTx,
    epoch,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, LazyLock, Mutex, Weak,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};
type Registry = BTreeMap<PathBuf, Weak<Catalog>>;
static ROOTS: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

#[derive(Debug)]
struct Writer {
    db: Connection,
    apple_ok: bool,
    #[cfg(any(test, feature = "test-support"))]
    fault: Option<(usize, CommitError)>,
    #[cfg(any(test, feature = "test-support"))]
    unknown: Option<crate::fixture::UnknownCommit>,
}
pub(crate) type ScopeCache = Arc<Mutex<Option<Vec<crate::browse::ScopeRow>>>>;

#[derive(Default, Debug)]
struct Publication {
    history: VecDeque<ChangeSet>,
    open_scopes: ScopeCache,
    fresh_apple_scan: bool,
}

#[derive(Debug)]
pub struct Catalog {
    writer: Mutex<Writer>,
    readers: [Mutex<Connection>; 3],
    free: Mutex<Vec<usize>>,
    ready: Condvar,
    publication: Mutex<Publication>,
    seq: AtomicU64,
    largest: AtomicUsize,
    temp: Option<Temp>,
}
struct Lease<'a>(&'a Catalog, usize);
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.0
            .free
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(self.1);
        self.0.ready.notify_one();
    }
}
fn configure(db: Connection, kib: i64) -> Result<Connection> {
    db.execute_batch(
        "PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000; PRAGMA
                 journal_size_limit=67108864;",
    )?;
    db.pragma_update(None, "cache_size", -kib)?;
    db.set_prepared_statement_cache_capacity(64);
    #[cfg(feature = "test-support")]
    crate::fixture::trace_open(&db);
    Ok(db)
}
fn release_scanned_pages(writer: &Connection) {
    writer.execute_batch("PRAGMA shrink_memory").ok();
}
#[cfg(feature = "perf")]
static COMMIT_MS: Mutex<Vec<f64>> = Mutex::new(Vec::new());

impl Catalog {
    #[cfg(feature = "perf")]
    #[must_use]
    pub fn take_commit_ms() -> Vec<f64> {
        COMMIT_MS
            .lock()
            .map_or_else(|_| Vec::new(), |mut samples| std::mem::take(&mut *samples))
    }

    /// On iOS the native owner supplies a completeUntilFirstUserAuthentication directory.
    pub fn open(root: &Path) -> Result<Arc<Self>> {
        std::fs::create_dir_all(root)?;
        let root = root.canonicalize()?;
        let mut roots = ROOTS.lock().map_err(|_| StoreError::Storage)?;
        roots.retain(|_, w| w.strong_count() > 0);
        if let Some(c) = roots.get(&root).and_then(Weak::upgrade) {
            return Ok(c);
        }
        let catalog = Arc::new(Self::connect(&root)?);
        roots.insert(root, Arc::downgrade(&catalog));
        Ok(catalog)
    }
    pub(crate) fn connect(root: &Path) -> Result<Self> {
        let path = root.join("catalog.sqlite3");
        let db = configure(epoch::open(&path)?, 8192)?;
        // Only Apple previews need cross-connection visibility. Remote
        // membership belongs to the writer and must not grow the catalog WAL.
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA temp_store=FILE;
             CREATE TEMP TABLE remote_seen(scope_id INTEGER NOT NULL, asset_pk INTEGER PRIMARY KEY);
             CREATE INDEX temp.remote_by_scope ON remote_seen(scope_id);
             CREATE TEMP TABLE active_scan(scope_id INTEGER PRIMARY KEY, generation INTEGER,
                 cursor INTEGER DEFAULT 0);
             CREATE TEMP TABLE full_access(scope_id INTEGER PRIMARY KEY);",
        )?;
        let page_bytes: i64 = db.pragma_query_value(None, "page_size", |row| row.get(0))?;
        db.pragma_update(None, "wal_autocheckpoint", 48 * 1024 * 1024 / page_bytes)?;
        let reader = || {
            configure(
                Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
                4096,
            )
            .map(Mutex::new)
        };
        let mut catalog = Self {
            writer: Mutex::new(Writer {
                db,
                apple_ok: false,
                #[cfg(any(test, feature = "test-support"))]
                fault: None,
                #[cfg(any(test, feature = "test-support"))]
                unknown: None,
            }),
            readers: [reader()?, reader()?, reader()?],
            free: Mutex::new(vec![0, 1, 2]),
            ready: Condvar::new(),
            publication: Mutex::default(),
            seq: AtomicU64::default(),
            largest: AtomicUsize::default(),
            temp: None,
        };
        catalog.recover_open()?;
        catalog.seq.store(0, Ordering::Release);
        catalog
            .publication
            .get_mut()
            .map_err(|_| StoreError::Storage)?
            .history
            .clear();
        Ok(catalog)
    }
    pub fn snapshot<T>(&self, f: impl FnOnce(&ReadTx<'_>, ChangeSeq) -> Result<T>) -> Result<T> {
        self.read(|tx| {
            let guard = self.publication.lock().map_err(|_| StoreError::Storage)?;
            tx.db
                .query_row("SELECT id FROM photo LIMIT 1", [], |_| Ok(()))
                .optional()?;
            let seq = self.seq();
            // Pair the hint with the exact same pinned WAL snapshot and
            // sequence. Never consult it from a running read transaction.
            let fresh_apple_scan = guard.fresh_apple_scan;
            let open_scopes = Some(guard.open_scopes.clone());
            drop(guard);
            f(
                &ReadTx {
                    db: tx.db,
                    open_scopes,
                    fresh_apple_scan,
                },
                seq,
            )
        })
    }
    pub fn read<T>(&self, f: impl FnOnce(&ReadTx<'_>) -> Result<T>) -> Result<T> {
        let mut free = self.free.lock().map_err(|_| StoreError::Storage)?;
        while free.is_empty() {
            free = self.ready.wait(free).map_err(|_| StoreError::Storage)?;
        }
        let lease = Lease(self, free.pop().ok_or(StoreError::Storage)?);
        drop(free);
        let mut db = self.readers[lease.1]
            .lock()
            .map_err(|_| StoreError::Storage)?;
        let tx = db.transaction()?;
        f(&ReadTx {
            db: &tx,
            fresh_apple_scan: false,
            open_scopes: None,
        })
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn fail_commit(&self, n: usize, error: CommitError) -> Result<()> {
        self.writer.lock().map_err(|_| StoreError::Storage)?.fault = Some((n, error));
        Ok(())
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn unknown_commit(&self, fault: crate::fixture::UnknownCommit) -> Result<()> {
        self.writer.lock().map_err(|_| StoreError::Storage)?.unknown = Some(fault);
        Ok(())
    }
    pub fn write<T>(
        &self,
        f: impl FnOnce(&mut WriteTx<'_>) -> Result<T>,
    ) -> std::result::Result<Committed<T>, CommitError> {
        let mut writer = self.writer.lock().map_err(|_| StoreError::Storage)?;
        let w = &mut *writer;
        let sql =
            w.db.transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(StoreError::from)?;
        let mut tx = WriteTx {
            db: &sql,
            dirty: crate::materialize::Dirty::default(),
            changes: ChangeSet::default(),
            fresh_apple_scan: self
                .publication
                .lock()
                .map_err(|_| StoreError::Storage)?
                .fresh_apple_scan,
            apple_ok: w.apple_ok,
            scan_ended: false,
            live: crate::journal::LiveWrites::default(),
        };
        let value = f(&mut tx)?;
        tx.live.validate().map_err(StoreError::from)?;
        let size = tx.repair()?;
        let WriteTx {
            changes,
            apple_ok,
            fresh_apple_scan,
            scan_ended,
            ..
        } = tx;
        #[cfg(any(test, feature = "test-support"))]
        let fault = if let Some((n, _)) = &mut w.fault {
            *n = n.saturating_sub(1);
            if *n == 0 {
                w.fault.take().map(|(_, e)| e)
            } else {
                None
            }
        } else {
            None
        };
        #[cfg(any(test, feature = "test-support"))]
        if let Some(e @ CommitError::Rejected(_)) = fault {
            return Err(e);
        }
        #[cfg(any(test, feature = "test-support"))]
        let unknown = w.unknown.take();
        #[cfg(any(test, feature = "test-support"))]
        if let Some(mode) = unknown {
            match mode {
                crate::fixture::UnknownCommit::Missing => {
                    return Err(CommitError::Unknown(StoreError::Storage));
                }
                crate::fixture::UnknownCommit::OtherAttempt => {
                    sql.execute_batch("UPDATE journal SET attempt_id=randomblob(16); UPDATE receipt SET attempt_id=randomblob(16);").map_err(StoreError::from)?;
                }
                crate::fixture::UnknownCommit::Landed => {}
            }
        }
        let mut publication = self.publication.lock().map_err(|_| StoreError::Storage)?;
        #[cfg(feature = "perf")]
        let start = std::time::Instant::now();
        if let Err(e) = sql.commit() {
            if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
                return Err(CommitError::Rejected(StoreError::Invalid));
            }
            *publication = Publication::default();
            self.seq.fetch_add(1, Ordering::Release);
            return Err(CommitError::Unknown(StoreError::Storage));
        }
        #[cfg(feature = "perf")]
        if let Ok(mut samples) = COMMIT_MS.lock() {
            samples.push(start.elapsed().as_secs_f64() * 1000.);
        }
        publication.fresh_apple_scan = fresh_apple_scan;
        if scan_ended {
            release_scanned_pages(&w.db);
        }
        // A write that only toggles a favorite cannot change scope counts.
        // Retired snapshots may still populate their own cache after a commit.
        if changes.existing_assets != crate::ExistingAssets::FavoriteOnly {
            publication.open_scopes = ScopeCache::default();
        }
        let history = &mut publication.history;
        w.apple_ok = apple_ok;
        self.largest.fetch_max(size, Ordering::Relaxed);
        if history.len() == 64 {
            history.pop_front();
        }
        history.push_back(changes);
        let seq = ChangeSeq(self.seq.fetch_add(1, Ordering::Release) + 1);
        #[cfg(any(test, feature = "test-support"))]
        if let Some(e) = fault {
            return Err(e);
        }
        #[cfg(any(test, feature = "test-support"))]
        if unknown.is_some() {
            return Err(CommitError::Unknown(StoreError::Storage));
        }
        Ok(Committed { value, seq })
    }
    #[must_use]
    pub fn seq(&self) -> ChangeSeq {
        ChangeSeq(self.seq.load(Ordering::Acquire))
    }
    #[must_use]
    pub fn largest_closure(&self) -> usize {
        self.largest.load(Ordering::Relaxed)
    }
    #[must_use]
    pub fn changes_since(&self, seq: ChangeSeq) -> Changes {
        let publication = self
            .publication
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let history = &publication.history;
        let now = self.seq();
        let n = usize::try_from(now.0.wrapping_sub(seq.0)).unwrap_or(usize::MAX);
        if n > history.len() {
            Changes::Reset(now)
        } else {
            Changes::Since(
                now,
                history.iter().skip(history.len() - n).cloned().collect(),
            )
        }
    }
}

#[derive(Debug)]
pub(crate) struct Temp(pub(crate) PathBuf);
impl Temp {
    pub(crate) fn new() -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let root = std::env::temp_dir().join(format!(
                "suwop-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&root) {
                Ok(()) => return Ok(Self(root)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            }
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Catalog {
    #[cfg(feature = "test-support")]
    pub fn flush_fixture(&self) -> Result<()> {
        let writer = self.writer.lock().map_err(|_| StoreError::Storage)?;
        let busy: i64 = writer
            .db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        if busy != 0 {
            return Err(StoreError::Storage);
        }
        Ok(())
    }

    pub fn open_temp() -> Result<Arc<Self>> {
        let root = Temp::new()?;
        let mut c = Self::connect(&root.0)?;
        c.temp = Some(root);
        Ok(Arc::new(c))
    }
}
