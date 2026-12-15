//! What the storage requests are and where their time goes, counted in
//! diagnostics builds (printed with the GPU side's report every five
//! seconds, `clancy_gpu::on_report`) and in release builds only with
//! `CLANCY_DS_STATS=1` (off by default; the report then limits itself).
//! Requests by kind (zlib, BCPack by BC format,
//! both, plain) with their destination bytes, destination sizes, the
//! sources (file or memory), each request's time by phase (exclusive:
//! the phase a stretch is in when it ends is charged it alone), the waits
//! (in the queue before a worker takes the request; from the title's
//! Submit to the status entry it polls), the queue's depth, the staging
//! refusals, the staging peak and head-of-line bypasses, the title's
//! full-queue waits, running against the worker count and the
//! decoded-result store's counts. Counting only: no order, staging or
//! lock changes with it on, and off the calls below are one cached flag
//! load (no clock read, no allocation).

/// Where a worker's time goes while it runs a request.
#[derive(Clone, Copy)]
pub(super) enum Phase {
    /// Reading the source file (or a memory source into a buffer).
    Read,
    Inflate,
    /// BCPack.
    Unpack,
    /// Writing the destination: everything in `into_destination` outside
    /// the decode it runs (page arrays, views, a buffer's copy).
    Write,
    /// Looking up and reading the decoded-result store, and copying a
    /// decoded result for it.
    Store,
}

/// How a request was served.
#[derive(Clone, Copy)]
pub(super) enum Served {
    /// No decoding: read (or copied) into the destination.
    Plain,
    /// Inflated and/or unpacked.
    Decoded,
    /// Its decoded bytes came from the store.
    Stored,
    Failed,
}

/// Whether the counters below run: always in diagnostics builds; in
/// release only with `CLANCY_DS_STATS=1` (default off), read once.
#[cfg(feature = "diagnostics")]
pub(super) fn ds_stats() -> bool {
    true
}

/// Whether the counters below run (see the diagnostics variant).
#[cfg(not(feature = "diagnostics"))]
pub(super) fn ds_stats() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = clancy_core::switch::flag("CLANCY_DS_STATS", false);
        tracing::info!(on, "dstorage: request counters (CLANCY_DS_STATS)");
        on
    })
}

pub(super) use on::*;

mod on {
    use std::cell::Cell;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Instant;

    use super::super::{BCPACK, MEMORY_SOURCE, Request, ZLIB, store};
    use super::{Phase, Served, ds_stats};

    /// When a request or status entry was submitted; nothing kept while
    /// the counters are off, so no clock is read then.
    #[derive(Clone, Copy)]
    pub(crate) struct Stamp(Option<Instant>);

    impl Stamp {
        pub(crate) fn now() -> Stamp {
            Stamp(ds_stats().then(Instant::now))
        }

        /// A stamp kept also when `also` (the age boost) needs the
        /// waiting age even with the counters off.
        pub(crate) fn now_if(also: bool) -> Stamp {
            Stamp((ds_stats() || also).then(Instant::now))
        }

        /// Milliseconds since the stamp; none when none was kept.
        pub(crate) fn age_ms(&self) -> Option<u64> {
            self.0.map(|t| t.elapsed().as_millis() as u64)
        }
    }

    const PHASES: usize = 5;
    /// Plain, decoded, stored (failed requests are counted, not timed).
    const SERVED: usize = 3;
    /// Kinds: plain, zlib, BCPack by BC format (2 + format), zlib then
    /// BCPack (18 + format).
    const KINDS: usize = 34;
    /// Destination sizes: up to 4 KiB, 16, 64, 256 KiB, 1, 4, 16 MiB, more.
    const SIZES: usize = 8;

    static REQUESTS: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
    static BYTES: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
    static BY_SIZE: [AtomicU64; SIZES] = [const { AtomicU64::new(0) }; SIZES];
    /// File and memory sources.
    static SOURCES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    static FAILED: AtomicU64 = AtomicU64::new(0);
    static SERVED_N: [AtomicU64; SERVED] = [const { AtomicU64::new(0) }; SERVED];
    static SERVED_BYTES: [AtomicU64; SERVED] = [const { AtomicU64::new(0) }; SERVED];
    static PHASE_NS: [[AtomicU64; PHASES]; SERVED] =
        [const { [const { AtomicU64::new(0) }; PHASES] }; SERVED];
    static REFUSED: AtomicU64 = AtomicU64::new(0);
    static DEPTH: AtomicU64 = AtomicU64::new(0);
    /// Head-of-line bypasses run, the staged-bytes peak and the staging
    /// limit it is read against.
    static HOL_BYPASSES: AtomicU64 = AtomicU64::new(0);
    static STAGED_PEAK: AtomicU64 = AtomicU64::new(0);
    static STAGING: AtomicU64 = AtomicU64::new(0);
    /// Workers running a request now and the most at once.
    static RUNNING: AtomicU64 = AtomicU64::new(0);
    static RUNNING_PEAK: AtomicU64 = AtomicU64::new(0);
    /// Full-queue waits of the title: how many, their microseconds in
    /// all and the worst one.
    static QUEUE_FULL: AtomicU64 = AtomicU64::new(0);
    static QUEUE_FULL_US: AtomicU64 = AtomicU64::new(0);
    static QUEUE_FULL_WORST_US: AtomicU64 = AtomicU64::new(0);
    /// Finished requests since the last self-report check (release only;
    /// diagnostics reports on the GPU side's clock).
    #[cfg(not(feature = "diagnostics"))]
    static FINISHED: AtomicU64 = AtomicU64::new(0);
    /// One report at a time, however it was asked for.
    static REPORTING: Mutex<()> = Mutex::new(());
    /// Microseconds: each request's wait in the queue, each status entry's
    /// from its Submit.
    static QUEUE_US: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static STATUS_US: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);

    thread_local! {
        /// The phase this worker is in and since when, and the nanoseconds
        /// charged to each phase of its request so far.
        static NOW: Cell<(Option<Phase>, Option<Instant>)> = const { Cell::new((None, None)) };
        static SPENT: Cell<[u64; PHASES]> = const { Cell::new([0; PHASES]) };
    }

    /// Charges the stretch since the last boundary to the phase it was in;
    /// `next` is the phase from now.
    fn boundary(next: Option<Phase>) -> Option<Phase> {
        let now = Instant::now();
        let (phase, since) = NOW.get();
        if let (Some(phase), Some(since)) = (phase, since) {
            let mut spent = SPENT.get();
            spent[phase as usize] += now.duration_since(since).as_nanos() as u64;
            SPENT.set(spent);
        }
        NOW.set((next, Some(now)));
        phase
    }

    /// Runs `f` in `phase`; a phase inside it takes its own stretch.
    pub(crate) fn timed<T>(phase: Phase, f: impl FnOnce() -> T) -> T {
        if !ds_stats() {
            return f();
        }
        let outer = boundary(Some(phase));
        let result = f();
        boundary(outer);
        result
    }

    /// A worker takes a request submitted at `queued`.
    pub(crate) fn started(queued: Stamp) {
        if !ds_stats() {
            return;
        }
        let running = RUNNING.fetch_add(1, Relaxed) + 1;
        RUNNING_PEAK.fetch_max(running, Relaxed);
        if let Some(queued) = queued.0 {
            push(&QUEUE_US, queued.elapsed().as_micros());
        }
        SINCE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Instant::now);
    }

    fn push(list: &Mutex<Vec<u32>>, us: u128) {
        list.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(us.min(u128::from(u32::MAX)) as u32);
    }

    /// A worker has run `request`.
    pub(crate) fn finished(request: &Request, served: Served) {
        if !ds_stats() {
            return;
        }
        boundary(None);
        let spent = SPENT.replace([0; PHASES]);
        let options = request.options;
        let bc = ((options & BCPACK) >> 1) as usize;
        let kind = match (options & ZLIB != 0, bc) {
            (false, 0) => 0,
            (true, 0) => 1,
            (false, bc) => 2 + bc,
            (true, bc) => 18 + bc,
        };
        let bytes = u64::from(request.destination_size);
        REQUESTS[kind].fetch_add(1, Relaxed);
        BYTES[kind].fetch_add(bytes, Relaxed);
        let size = (bytes.saturating_sub(1).max(1).ilog2().saturating_sub(10) as usize / 2).min(SIZES - 1);
        BY_SIZE[size].fetch_add(1, Relaxed);
        SOURCES[usize::from(options & MEMORY_SOURCE != 0)].fetch_add(1, Relaxed);
        let served = match served {
            Served::Plain => 0,
            Served::Decoded => 1,
            Served::Stored => 2,
            Served::Failed => {
                FAILED.fetch_add(1, Relaxed);
                RUNNING.fetch_sub(1, Relaxed);
                maybe_report();
                return;
            }
        };
        SERVED_N[served].fetch_add(1, Relaxed);
        SERVED_BYTES[served].fetch_add(bytes, Relaxed);
        for (sum, ns) in PHASE_NS[served].iter().zip(spent) {
            sum.fetch_add(ns, Relaxed);
        }
        RUNNING.fetch_sub(1, Relaxed);
        maybe_report();
    }

    /// The release report's own clock: every 1,024 finished requests,
    /// once the interval has run five seconds, the worker that crosses
    /// the count prints it. Diagnostics keeps the GPU side's report.
    #[cfg(feature = "diagnostics")]
    fn maybe_report() {}

    /// The release report's own clock (see the diagnostics variant).
    #[cfg(not(feature = "diagnostics"))]
    fn maybe_report() {
        if FINISHED.fetch_add(1, Relaxed) % 1024 != 1023 {
            return;
        }
        let due = SINCE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|since| since.elapsed() >= std::time::Duration::from_secs(5));
        if due {
            report();
        }
    }

    pub(crate) fn status_written(submitted: Stamp) {
        // The stamp itself is the gate: nothing kept while off, and this
        // runs under the scheduler lock.
        if let Some(submitted) = submitted.0 {
            push(&STATUS_US, submitted.elapsed().as_micros());
        }
    }

    /// Requests waiting for a worker after a submission.
    pub(crate) fn depth(waiting: usize) {
        if ds_stats() {
            DEPTH.fetch_max(waiting as u64, Relaxed);
        }
    }

    /// A start waited for staging space.
    pub(crate) fn refused() {
        if ds_stats() {
            REFUSED.fetch_add(1, Relaxed);
        }
    }

    /// A smaller request ran past a winner that did not fit staging.
    pub(crate) fn hol_bypass() {
        if ds_stats() {
            HOL_BYPASSES.fetch_add(1, Relaxed);
        }
    }

    /// Staged bytes after a start, and the limit they are read against.
    pub(crate) fn staged_peak(staged: u64, staging: u64) {
        if ds_stats() {
            STAGED_PEAK.fetch_max(staged, Relaxed);
            STAGING.store(staging, Relaxed);
        }
    }

    /// The title waited for room in a full queue since `waited` (the
    /// stamp is the gate, as in `status_written`).
    pub(crate) fn queue_blocked(waited: Stamp) {
        if let Some(waited) = waited.0 {
            let us = waited.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
            QUEUE_FULL.fetch_add(1, Relaxed);
            QUEUE_FULL_US.fetch_add(us, Relaxed);
            QUEUE_FULL_WORST_US.fetch_max(us, Relaxed);
        }
    }

    fn take(a: &AtomicU64) -> u64 {
        a.swap(0, Relaxed)
    }

    fn mb(bytes: u64) -> f64 {
        bytes as f64 / 1e6
    }

    /// Median, 99th percentile and worst, in ms, and how many.
    fn spread(list: &Mutex<Vec<u32>>) -> String {
        let mut us = std::mem::take(&mut *list.lock().unwrap_or_else(|e| e.into_inner()));
        if us.is_empty() {
            return "none".into();
        }
        us.sort_unstable();
        let at = |q: f64| f64::from(us[((us.len() - 1) as f64 * q) as usize]) / 1e3;
        format!(
            "median {:.2} ms, 99% {:.1}, worst {:.1} ({})",
            at(0.5),
            at(0.99),
            at(1.0),
            us.len()
        )
    }

    /// The lines, every five seconds while requests run (diagnostics on
    /// the GPU side's report clock at debug, release from `maybe_report`
    /// at info, so a play log carries them). An interval starts at the
    /// first request after an idle one, else at the last report.
    pub(crate) fn report() {
        if !ds_stats() {
            return;
        }
        let _reporting = REPORTING.lock().unwrap_or_else(|e| e.into_inner());
        macro_rules! say {
            ($($arg:tt)*) => {
                if cfg!(feature = "diagnostics") {
                    tracing::debug!($($arg)*)
                } else {
                    tracing::info!($($arg)*)
                }
            };
        }
        let mut interval = SINCE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(since) = interval.take() else {
            return;
        };
        let requests: [u64; KINDS] = std::array::from_fn(|k| take(&REQUESTS[k]));
        if requests.iter().sum::<u64>() > 0 {
            *interval = Some(Instant::now());
        }
        drop(interval);
        let seconds = since.elapsed().as_secs_f64();
        let (waiting, running, workers, oldest_ms) = super::super::depth_now();
        let bytes: [u64; KINDS] = std::array::from_fn(|k| take(&BYTES[k]));
        let name = |k: usize| match k {
            0 => "plain".to_string(),
            1 => "zlib".to_string(),
            2..18 => format!("BC{}", k - 2),
            _ => format!("zlib+BC{}", k - 18),
        };
        let kinds: Vec<String> = (0..KINDS)
            .filter(|&k| requests[k] > 0)
            .map(|k| format!("{} {} ({:.1} MB)", name(k), requests[k], mb(bytes[k])))
            .collect();
        let sources = SOURCES.each_ref().map(take);
        say!(
            "dstorage requests, last {seconds:.1} s: {} ({:.1} MB of destination; file sources {}, memory {}), \
             failed {}; by kind: {}",
            requests.iter().sum::<u64>(),
            mb(bytes.iter().sum()),
            sources[0],
            sources[1],
            take(&FAILED),
            kinds.join(", ")
        );
        let sizes = BY_SIZE.each_ref().map(take);
        say!(
            "dstorage destination sizes: to 4 KiB {}, 4-16 KiB {}, 16-64 KiB {}, 64-256 KiB {}, 256 KiB-1 MiB {}, \
             1-4 MiB {}, 4-16 MiB {}, over 16 MiB {}",
            sizes[0], sizes[1], sizes[2], sizes[3], sizes[4], sizes[5], sizes[6], sizes[7]
        );
        let mut busy = 0;
        let served: Vec<String> = ["plain", "decoded", "from the store"]
            .iter()
            .enumerate()
            .map(|(s, what)| {
                let n = take(&SERVED_N[s]);
                let b = take(&SERVED_BYTES[s]);
                let ns = PHASE_NS[s].each_ref().map(take);
                busy += ns.iter().sum::<u64>();
                let per = |p: usize| ns[p] as f64 / 1e6 / n.max(1) as f64;
                format!(
                    "{what} {n} ({:.1} MB): read {:.2}, inflate {:.2}, unpack {:.2}, write {:.2}, store {:.2} \
                     ({:.1} s in all)",
                    mb(b),
                    per(0),
                    per(1),
                    per(2),
                    per(3),
                    per(4),
                    ns.iter().sum::<u64>() as f64 / 1e9
                )
            })
            .collect();
        say!(
            "dstorage time per request, ms by phase (workers busy on average {:.2} of {workers}): {}",
            busy as f64 / 1e9 / seconds,
            served.join("; ")
        );
        say!(
            "dstorage waits: in the queue {}; Submit to status entry {}; queue now {waiting} waiting, {running} \
             running, most waiting after a Submit {}; staging refusals {}; oldest still waiting by class \
             (low/normal/high/realtime) {} ms",
            spread(&QUEUE_US),
            spread(&STATUS_US),
            take(&DEPTH),
            take(&REFUSED),
            oldest_ms.map(|ms| ms.to_string()).join("/")
        );
        let running_now = RUNNING.load(Relaxed);
        let running_peak = RUNNING_PEAK.swap(running_now, Relaxed);
        say!(
            "dstorage saturation: running now {running_now} of {workers} workers, most running {running_peak}; \
             peak staged {:.1} MB of {:.1} MB staging, head-of-line bypasses {}; \
             full-queue waits {} ({:.1} ms in all, worst {:.1} ms)",
            mb(take(&STAGED_PEAK)),
            mb(STAGING.load(Relaxed)),
            take(&HOL_BYPASSES),
            take(&QUEUE_FULL),
            take(&QUEUE_FULL_US) as f64 / 1e3,
            take(&QUEUE_FULL_WORST_US) as f64 / 1e3
        );
        store::report();
    }
}
