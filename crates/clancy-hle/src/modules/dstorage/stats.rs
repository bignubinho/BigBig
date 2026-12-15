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

    use super::super::{BCPACK, LANDING_QUEUE_CAP, MEMORY_SOURCE, Request, ZLIB, store};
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

        /// Microseconds since the stamp; none when none was kept.
        pub(crate) fn age_us(&self) -> Option<u64> {
            self.0.map(|t| t.elapsed().as_micros() as u64)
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
    /// I/O workers executing, landing jobs queued/running, and inline
    /// fallbacks because the landing queue was full (V3.7: one mixed
    /// RUNNING counted I/O + landing together and read as I/O
    /// saturation when the landing pool was the saturated side).
    struct Saturation {
        io: AtomicU64,
        io_peak: AtomicU64,
        queued: AtomicU64,
        queued_peak: AtomicU64,
        landing: AtomicU64,
        full: AtomicU64,
    }
    impl Saturation {
        const fn new() -> Saturation {
            Saturation {
                io: AtomicU64::new(0),
                io_peak: AtomicU64::new(0),
                queued: AtomicU64::new(0),
                queued_peak: AtomicU64::new(0),
                landing: AtomicU64::new(0),
                full: AtomicU64::new(0),
            }
        }
        fn io_started(&self) {
            let io = self.io.fetch_add(1, Relaxed) + 1;
            self.io_peak.fetch_max(io, Relaxed);
        }
        /// Handoff under the landing lock, after the push and before
        /// the wake: a landing pop must never decrement first.
        fn handed_to_landing(&self) {
            self.io.fetch_sub(1, Relaxed);
            let queued = self.queued.fetch_add(1, Relaxed) + 1;
            self.queued_peak.fetch_max(queued, Relaxed);
        }
        fn landing_started(&self) {
            self.queued.fetch_sub(1, Relaxed);
            self.landing.fetch_add(1, Relaxed);
        }
        fn leave(&self, from_landing: bool) {
            if from_landing {
                self.landing.fetch_sub(1, Relaxed);
            } else {
                self.io.fetch_sub(1, Relaxed);
            }
        }
        fn landing_full(&self) {
            self.full.fetch_add(1, Relaxed);
        }
        /// (io, io peak, queued, queued peak, landing, full fallbacks);
        /// peaks restart from the current value, fallbacks are taken.
        fn report(&self) -> (u64, u64, u64, u64, u64, u64) {
            let io = self.io.load(Relaxed);
            let queued = self.queued.load(Relaxed);
            (
                io,
                self.io_peak.swap(io, Relaxed),
                queued,
                self.queued_peak.swap(queued, Relaxed),
                self.landing.load(Relaxed),
                take(&self.full),
            )
        }
        #[cfg(test)]
        fn snapshot(&self) -> (u64, u64, u64) {
            (
                self.io.load(Relaxed),
                self.queued.load(Relaxed),
                self.landing.load(Relaxed),
            )
        }
    }
    static SATURATION: Saturation = Saturation::new();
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

    /// V3.8 stage-age histograms (`CLANCY_DS_STATS`): waits in ms
    /// buckets [0,1,5,10,25,50,100,200,500,1000,>1000] -- the tail
    /// is where the measured queue lives (median 157-647 ms, p99 to
    /// 1.53 s driving) -- with sum/max beside them. Two planes, no
    /// fake join by texture: this plane is ms by class x destination
    /// and by urgency tier; the GPU plane (`CLANCY_TEX_AGE`) is
    /// frames/submissions. Correlation is by time window, same route.
    const WAIT_BUCKETS: usize = 11;

    fn wait_bucket(ms: u64) -> usize {
        match ms {
            0 => 0,
            1..=4 => 1,
            5..=9 => 2,
            10..=24 => 3,
            25..=49 => 4,
            50..=99 => 5,
            100..=199 => 6,
            200..=499 => 7,
            500..=999 => 8,
            1000 => 9,
            _ => 10,
        }
    }

    struct Hist {
        counts: [AtomicU64; WAIT_BUCKETS],
        sum_us: AtomicU64,
        max_us: AtomicU64,
        bytes: AtomicU64,
    }

    impl Hist {
        const fn new() -> Hist {
            Hist {
                counts: [const { AtomicU64::new(0) }; WAIT_BUCKETS],
                sum_us: AtomicU64::new(0),
                max_us: AtomicU64::new(0),
                bytes: AtomicU64::new(0),
            }
        }
        fn record(&self, us: u64, bytes: u64) {
            self.counts[wait_bucket(us / 1000)].fetch_add(1, Relaxed);
            self.sum_us.fetch_add(us, Relaxed);
            self.max_us.fetch_max(us, Relaxed);
            self.bytes.fetch_add(bytes, Relaxed);
        }
        /// "n mean/max ms buckets [..]" and resets.
        fn take_line(&self) -> String {
            let counts: Vec<u64> = self.counts.iter().map(|c| take(c)).collect();
            let n: u64 = counts.iter().sum();
            let sum = take(&self.sum_us);
            let max = take(&self.max_us);
            let _ = take(&self.bytes);
            format!(
                "{n} mean {:.1} max {:.1} ms buckets {counts:?}",
                if n > 0 { sum as f64 / n as f64 / 1e3 } else { 0.0 },
                max as f64 / 1e3,
            )
        }
    }

    /// enqueue->Submit (title batching) and Submit->start (the
    /// measured queue), by class (4) x destination (0 mip buffer,
    /// 1 other); Submit->start also by urgency tier (0 first copy,
    /// 1 refill, 2 other).
    static ENQUEUE_WAIT: [[Hist; 2]; 4] =
        [const { [const { Hist::new() }; 2] }; 4];
    static QUEUE_WAIT: [[Hist; 2]; 4] = [const { [const { Hist::new() }; 2] }; 4];
    static QUEUE_WAIT_TIER: [Hist; 3] = [const { Hist::new() }; 3];
    /// Landing queue wait and landed() duration, by tier; duration
    /// also split inline (I/O worker) against pool.
    static LANDING_WAIT: [Hist; 3] = [const { Hist::new() }; 3];
    static LANDED_TOOK_TIER: [Hist; 3] = [const { Hist::new() }; 3];
    static LANDED_TOOK_INLINE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
    static LANDING_FULL_TIER: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
    static LANDING_BYTES_PEAK: AtomicU64 = AtomicU64::new(0);
    /// Head-of-line idle pauses: count, worst staged/winner bytes.
    static HOL_IDLE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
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

    /// Nanoseconds charged to each phase of one executed request,
    /// captured on the I/O worker that ran it and carried to whoever
    /// finishes it (the same worker inline, or a landing worker: V3.6
    /// moved `finished` across threads, the thread-local charge did
    /// not move, so mip time leaked into the next inline request).
    #[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
    pub(crate) struct Spent([u64; PHASES]);

    impl Spent {
        fn credit(&self, sums: &[AtomicU64; PHASES]) {
            for (sum, ns) in sums.iter().zip(self.0) {
                sum.fetch_add(ns, Relaxed);
            }
        }
    }

    fn take_spent_inner() -> Spent {
        boundary(None);
        Spent(SPENT.replace([0; PHASES]))
    }

    /// Takes this worker's charged phases for the request it just
    /// executed, clearing them so the next request on this thread
    /// starts from zero. Call once, top level, after `execute` --
    /// never inside `timed` (it would close the outer phase).
    pub(crate) fn take_spent() -> Spent {
        if ds_stats() {
            take_spent_inner()
        } else {
            Spent::default()
        }
    }

    /// Which served bucket a request's phases credit; failed requests
    /// are counted, not timed (their capture still zeroed the origin).
    fn phase_credit(served: Served, spent: Spent) -> Option<(usize, Spent)> {
        match served {
            Served::Plain => Some((0, spent)),
            Served::Decoded => Some((1, spent)),
            Served::Stored => Some((2, spent)),
            Served::Failed => None,
        }
    }

    /// An executed job was handed to the landing pool (call under the
    /// landing lock, after the push, before the wake).
    pub(crate) fn handed_to_landing() {
        if ds_stats() {
            SATURATION.handed_to_landing();
        }
    }

    /// A landing worker popped a job and is landing it.
    pub(crate) fn landing_started() {
        if ds_stats() {
            SATURATION.landing_started();
        }
    }

    /// A buffer job landed inline only because the queue was full.
    pub(crate) fn landing_full_tier(tier: u8) {
        if ds_stats() {
            SATURATION.landing_full();
            LANDING_FULL_TIER[(tier as usize).min(2)].fetch_add(1, Relaxed);
        }
    }

    /// Landing queue bytes now (peak kept for the byte-cap decision).
    pub(crate) fn landing_queued_bytes(bytes: u64) {
        if ds_stats() {
            LANDING_BYTES_PEAK.fetch_max(bytes, Relaxed);
        }
    }

    /// enqueue->Submit for one read (title batching).
    pub(crate) fn enqueue_wait(class: usize, dest_kind: u8, bytes: u64, enqueued: Stamp) {
        if ds_stats()
            && let Some(us) = enqueued.age_us()
        {
            ENQUEUE_WAIT[class.min(3)][(dest_kind as usize).min(1)].record(us, bytes);
        }
    }

    /// A landing job popped: its wait by tier.
    pub(crate) fn landing_wait(tier: u8, bytes: u64, queued_at: Stamp) {
        if ds_stats()
            && let Some(us) = queued_at.age_us()
        {
            LANDING_WAIT[(tier as usize).min(2)].record(us, bytes);
        }
    }

    /// `mips::landed` took `us` (detile/queue), inline or pool.
    pub(crate) fn landed_took(us: u64, inline: bool, tier: u8, bytes: u64) {
        if !ds_stats() {
            return;
        }
        LANDED_TOOK_TIER[(tier as usize).min(2)].record(us, bytes);
        if inline {
            LANDED_TOOK_INLINE[0].fetch_add(1, Relaxed);
            LANDED_TOOK_INLINE[1].fetch_add(us, Relaxed);
            LANDED_TOOK_INLINE[2].fetch_max(us, Relaxed);
        }
    }

    /// A start paused by the HoL bypass bound with work waiting:
    /// worker idle, queue non-empty, explained or not by these.
    pub(crate) fn hol_idle(winner_bytes: u64, staged: u64, bypasses: u64) {
        if ds_stats() {
            HOL_IDLE[0].fetch_add(1, Relaxed);
            HOL_IDLE[1].fetch_max(staged, Relaxed);
            HOL_IDLE[2].fetch_max(winner_bytes, Relaxed);
            let _ = bypasses;
        }
    }

    /// A worker takes a request submitted at `queued`.
    pub(crate) fn started(class: usize, dest_kind: u8, tier: u8, bytes: u64, queued: Stamp) {
        if !ds_stats() {
            return;
        }
        SATURATION.io_started();
        if let Some(us) = queued.age_us() {
            push(&QUEUE_US, u128::from(us));
            QUEUE_WAIT[class.min(3)][(dest_kind as usize).min(1)].record(us, bytes);
            QUEUE_WAIT_TIER[(tier as usize).min(2)].record(us, bytes);
        }
        SINCE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Instant::now);
    }

    fn push(list: &Mutex<Vec<u32>>, us: u128) {
        list.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(us.min(u128::from(u32::MAX)) as u32);
    }

    /// A worker has run `request`; `spent` was captured on the I/O
    /// worker that executed it (see [`take_spent`]), `from_landing`
    /// says which running counter this finish leaves.
    pub(crate) fn finished(request: &Request, served: Served, spent: Spent, from_landing: bool) {
        if !ds_stats() {
            return;
        }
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
        let Some((served, spent)) = phase_credit(served, spent) else {
            FAILED.fetch_add(1, Relaxed);
            SATURATION.leave(from_landing);
            maybe_report();
            return;
        };
        SERVED_N[served].fetch_add(1, Relaxed);
        SERVED_BYTES[served].fetch_add(bytes, Relaxed);
        spent.credit(&PHASE_NS[served]);
        SATURATION.leave(from_landing);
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
        let (waiting, running, workers, landing_workers, oldest_ms, census) =
            super::super::depth_now();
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
             in flight, most waiting after a Submit {}; staging refusals {}; oldest still waiting by class \
             (low/normal/high/realtime) {} ms",
            spread(&QUEUE_US),
            spread(&STATUS_US),
            take(&DEPTH),
            take(&REFUSED),
            oldest_ms.map(|ms| ms.to_string()).join("/")
        );
        let (io_now, io_peak, queued_now, queued_peak, landing_now, full) = SATURATION.report();
        say!(
            "dstorage saturation: io running now {io_now} of {workers} workers, most {io_peak}; \
             landing queued {queued_now} (peak {queued_peak}/{LANDING_QUEUE_CAP}, full fallbacks {full}), \
             landing running {landing_now} of {landing_workers}; \
             peak staged {:.1} MB of {:.1} MB staging, head-of-line bypasses {}; \
             full-queue waits {} ({:.1} ms in all, worst {:.1} ms)",
            mb(take(&STAGED_PEAK)),
            mb(STAGING.load(Relaxed)),
            take(&HOL_BYPASSES),
            take(&QUEUE_FULL),
            take(&QUEUE_FULL_US) as f64 / 1e3,
            take(&QUEUE_FULL_WORST_US) as f64 / 1e3
        );
        // V3.8 stage ages, appended after the original lines.
        let class_names = ["low", "normal", "high", "realtime"];
        let mut enqueue = Vec::new();
        let mut queue = Vec::new();
        for class in 0..4 {
            enqueue.push(format!(
                "{} buffer {} / other {}",
                class_names[class],
                ENQUEUE_WAIT[class][0].take_line(),
                ENQUEUE_WAIT[class][1].take_line()
            ));
            queue.push(format!(
                "{} buffer {} / other {}",
                class_names[class],
                QUEUE_WAIT[class][0].take_line(),
                QUEUE_WAIT[class][1].take_line()
            ));
        }
        say!(
            "dstorage stage enqueue->submit: {}; submit->start: {}; submit->start by tier first/refill/other: {} / {} / {}",
            enqueue.join("; "),
            queue.join("; "),
            QUEUE_WAIT_TIER[0].take_line(),
            QUEUE_WAIT_TIER[1].take_line(),
            QUEUE_WAIT_TIER[2].take_line(),
        );
        let inline_n = take(&LANDED_TOOK_INLINE[0]);
        let inline_us = take(&LANDED_TOOK_INLINE[1]);
        say!(
            "dstorage landing by tier first/refill/other: wait {} / {} / {}; landed took {} / {} / {}; \
             inline took {} jobs mean {:.2} max {:.2} ms; full fallbacks by tier {}/{}/{}; queued bytes peak {:.1} MB; \
             hol idle pauses {} (staged max {:.1} MB, winner max {:.1} MB)",
            LANDING_WAIT[0].take_line(),
            LANDING_WAIT[1].take_line(),
            LANDING_WAIT[2].take_line(),
            LANDED_TOOK_TIER[0].take_line(),
            LANDED_TOOK_TIER[1].take_line(),
            LANDED_TOOK_TIER[2].take_line(),
            inline_n,
            if inline_n > 0 { inline_us as f64 / inline_n as f64 / 1e3 } else { 0.0 },
            take(&LANDED_TOOK_INLINE[2]) as f64 / 1e3,
            take(&LANDING_FULL_TIER[0]),
            take(&LANDING_FULL_TIER[1]),
            take(&LANDING_FULL_TIER[2]),
            mb(take(&LANDING_BYTES_PEAK)),
            take(&HOL_IDLE[0]),
            mb(take(&HOL_IDLE[1])),
            mb(take(&HOL_IDLE[2])),
        );
        say!(
            "dstorage census now: oldest non-front by class {} ms; waiting by class {:?} ({:.1}/{:.1}/{:.1}/{:.1} MB); \
             tier0 behind a front {}; front blocking the oldest non-front: class {} tier {} {:.1} MB",
            census.oldest_nonfront_ms.map(|ms| ms.to_string()).join("/"),
            census.waiting_by_class,
            mb(census.waiting_bytes_by_class[0]),
            mb(census.waiting_bytes_by_class[1]),
            mb(census.waiting_bytes_by_class[2]),
            mb(census.waiting_bytes_by_class[3]),
            census.tier0_behind_front,
            census.front_blocking_class,
            census.front_blocking_tier,
            mb(census.front_blocking_bytes),
        );
        store::report();
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn captured_spent_never_leaks_into_the_next_request() {
            // The V3.6 bug: a mip request's Store charge stayed on the
            // I/O thread and credited the next inline (plain) request.
            let mut charged = [0; PHASES];
            charged[Phase::Store as usize] = 123;
            SPENT.set(charged);
            let mip = take_spent_inner();
            assert_eq!(mip.0[Phase::Store as usize], 123);
            assert_eq!(SPENT.get(), [0; PHASES], "capture zeroes the origin");
            let mut next = [0; PHASES];
            next[Phase::Read as usize] = 7;
            SPENT.set(next);
            let plain = take_spent_inner();
            assert_eq!(plain.0[Phase::Store as usize], 0, "no Store inherited");
            assert_eq!(plain.0[Phase::Read as usize], 7);
            // Credit lands in each request's own bucket.
            let (bucket, spent) = phase_credit(Served::Stored, mip).unwrap();
            assert_eq!(bucket, 2);
            let sums: [AtomicU64; PHASES] = [const { AtomicU64::new(0) }; PHASES];
            spent.credit(&sums);
            assert_eq!(sums[Phase::Store as usize].load(Relaxed), 123);
            assert!(phase_credit(Served::Failed, plain).is_none(), "failed: counted, not timed");
        }

        #[test]
        fn wait_buckets_cover_the_measured_tail() {
            assert_eq!(
                [0, 1, 4, 5, 9, 10, 24, 25, 49, 50, 99, 100, 199, 200, 499, 500, 999, 1000, 1001]
                    .map(wait_bucket),
                [0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 10]
            );
        }

        #[test]
        fn saturation_separates_io_from_landing() {
            let s = Saturation::new();
            s.io_started();
            s.io_started();
            assert_eq!(s.snapshot(), (2, 0, 0));
            s.handed_to_landing();
            assert_eq!(s.snapshot(), (1, 1, 0));
            s.landing_started();
            assert_eq!(s.snapshot(), (1, 0, 1));
            s.leave(true);
            assert_eq!(s.snapshot(), (1, 0, 0));
            s.leave(false);
            assert_eq!(s.snapshot(), (0, 0, 0));
            for _ in 0..LANDING_QUEUE_CAP {
                s.io_started();
                s.handed_to_landing();
            }
            assert_eq!(s.snapshot(), (0, LANDING_QUEUE_CAP as u64, 0));
            let (_, _, queued, queued_peak, _, _) = s.report();
            assert_eq!((queued, queued_peak), (LANDING_QUEUE_CAP as u64, LANDING_QUEUE_CAP as u64));
        }
    }
}
