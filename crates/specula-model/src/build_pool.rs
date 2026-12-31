#![forbid(unsafe_code)]
//! Pagefile-safe cooperative build thread pool for deterministic procedural modelling stages.
//!
//! - On `wasm32`, executes sequentially in `0..N` index order with zero `std::thread` usage
//!   (`AGENTS.md` Rule 10 F6 portability).
//! - On native targets, a process-wide atomic helper-token semaphore initialized from
//!   `SPECULA_BUILD_THREADS` (default `min(available_parallelism, 6)`; `1` -> sequential inline)
//!   bounds helper threads across nested calls. Calling threads always run inline without needing
//!   a token (deadlock-free), RAII `Drop` guards restore tokens on panic, and outputs merge in `0..N`.

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, OnceLock};

    pub(super) fn parse_budget(env_val: Option<&str>, hw: usize) -> usize {
        let default = hw.clamp(1, 6);
        env_val.and_then(|s| s.trim().parse::<usize>().ok()).map_or(default, |n| n.clamp(1, 64))
    }

    fn take_lock<T>(m: &Mutex<Option<T>>) -> Option<T> { m.lock().unwrap_or_else(|e| e.into_inner()).take() }

    pub(crate) struct BuildPool { pub(super) budget: usize, free_tokens: AtomicUsize }
    struct TokenGuard<'a> { pool: &'a BuildPool, held: usize }

    impl<'a> TokenGuard<'a> {
        fn acquire(pool: &'a BuildPool, wanted: usize) -> Self {
            let mut cur = pool.free_tokens.load(Ordering::Relaxed);
            while wanted != 0 && cur != 0 {
                let take = wanted.min(cur);
                match pool.free_tokens.compare_exchange_weak(cur, cur - take, Ordering::Acquire, Ordering::Relaxed) {
                    Ok(_) => return Self { pool, held: take },
                    Err(actual) => cur = actual,
                }
            }
            Self { pool, held: 0 }
        }
        fn pop_one(&mut self) -> Option<Self> { (self.held != 0).then(|| { self.held -= 1; Self { pool: self.pool, held: 1 } }) }
    }

    impl Drop for TokenGuard<'_> {
        fn drop(&mut self) { if self.held != 0 { self.pool.free_tokens.fetch_add(self.held, Ordering::Release); } }
    }

    impl BuildPool {
        pub(crate) fn with_budget(budget: usize) -> Self {
            let b = budget.clamp(1, 64);
            Self { budget: b, free_tokens: AtomicUsize::new(b - 1) }
        }

        #[cfg(test)]
        pub(super) fn available_tokens(&self) -> usize { self.free_tokens.load(Ordering::Acquire) }

        fn run_workers<R: Send, F: Fn() -> R + Sync>(&self, wanted_workers: usize, f: F) -> Vec<R> {
            let mut guard = TokenGuard::acquire(self, wanted_workers.saturating_sub(1));
            if guard.held == 0 { return vec![f()]; }
            let f_ref = &f;
            #[allow(clippy::disallowed_methods, reason = "caller merges independent worker outputs in deterministic index order")]
            let (inline_res, helper_res) = std::thread::scope(|sc| {
                let mut handles = Vec::with_capacity(guard.held);
                while let Some(token) = guard.pop_one() {
                    handles.push(sc.spawn(move || { let _token = token; f_ref() }));
                }
                let inline_res = catch_unwind(AssertUnwindSafe(f_ref));
                let helper_res: Vec<_> = handles.into_iter().map(|h| h.join()).collect();
                (inline_res, helper_res)
            });
            let mut out = Vec::with_capacity(1 + helper_res.len());
            out.push(inline_res.unwrap_or_else(|p| resume_unwind(p)));
            for res in helper_res { out.push(res.unwrap_or_else(|p| resume_unwind(p))); }
            out
        }

        pub(crate) fn map_indexed<T: Sync, R: Send, F: Fn(usize, &T) -> R + Sync>(&self, items: &[T], f: &F) -> Vec<R> {
            let len = items.len();
            if len <= 1 { return items.iter().enumerate().map(|(i, item)| f(i, item)).collect(); }
            let next = AtomicUsize::new(0);
            let parts = self.run_workers(len, || {
                let mut local = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= len { break; }
                    local.push((i, f(i, &items[i])));
                }
                local
            });
            let mut slots: Vec<Option<R>> = (0..len).map(|_| None).collect();
            for (i, val) in parts.into_iter().flatten() { slots[i] = Some(val); }
            slots.into_iter().map(|s| s.expect("all indices 0..len populated")).collect()
        }

        pub(crate) fn join<A: Send, B: Send, FA: FnOnce() -> A + Send, FB: FnOnce() -> B + Send>(&self, fa: FA, fb: FB) -> (A, B) {
            let (a_fn, b_fn) = (Mutex::new(Some(fa)), Mutex::new(Some(fb)));
            let (a_out, b_out) = (Mutex::new(None), Mutex::new(None));
            self.run_workers(2, || {
                if let Some(run_a) = take_lock(&a_fn) { *a_out.lock().unwrap_or_else(|e| e.into_inner()) = Some(run_a()); }
                if let Some(run_b) = take_lock(&b_fn) { *b_out.lock().unwrap_or_else(|e| e.into_inner()) = Some(run_b()); }
            });
            (take_lock(&a_out).expect("join left"), take_lock(&b_out).expect("join right"))
        }

        pub(crate) fn slices_mut<T: Send, F: Fn(usize, &mut [T]) + Sync>(&self, slice: &mut [T], unit_len: usize, max_workers: usize, f: &F) {
            if slice.is_empty() { return; }
            let unit = unit_len.max(1);
            let num_units = slice.len().div_ceil(unit);
            let units_per = num_units.div_ceil(max_workers.max(1).min(num_units));
            let chunks: Vec<_> = slice.chunks_mut(units_per.saturating_mul(unit).max(1)).map(|c| Mutex::new(Some(c))).collect();
            let next = AtomicUsize::new(0);
            self.run_workers(chunks.len(), || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= chunks.len() { break; }
                if let Some(sub) = take_lock(&chunks[i]) { f(i * units_per, sub); }
            });
        }
    }

    pub(super) fn global_pool() -> &'static BuildPool {
        static POOL: OnceLock<BuildPool> = OnceLock::new();
        POOL.get_or_init(|| {
            let hw = std::thread::available_parallelism().map_or(4, |n| n.get());
            BuildPool::with_budget(parse_budget(std::env::var("SPECULA_BUILD_THREADS").ok().as_deref(), hw))
        })
    }
}

/// Configured total worker budget for this process (`1` on `wasm32`).
pub fn thread_budget() -> usize {
    #[cfg(target_arch = "wasm32")] { 1 }
    #[cfg(not(target_arch = "wasm32"))] { native::global_pool().budget }
}

/// Evaluates `f(index, &items[index])` across the cooperative build pool and returns outputs in
/// deterministic `0..items.len()` order (bit-identical across every thread budget and on `wasm32`).
pub fn parallel_map_indexed<T: Sync, R: Send, F: Fn(usize, &T) -> R + Sync>(items: &[T], f: F) -> Vec<R> {
    #[cfg(target_arch = "wasm32")] { items.iter().enumerate().map(|(i, item)| f(i, item)).collect() }
    #[cfg(not(target_arch = "wasm32"))] { native::global_pool().map_indexed(items, &f) }
}

/// Runs two independent closures `(fa, fb)`, executing concurrently when a helper token is free
/// and falling back to inline sequential execution when `0` tokens remain or on `wasm32`.
pub fn join<A: Send, B: Send, FA: FnOnce() -> A + Send, FB: FnOnce() -> B + Send>(fa: FA, fb: FB) -> (A, B) {
    #[cfg(target_arch = "wasm32")] { (fa(), fb()) }
    #[cfg(not(target_arch = "wasm32"))] { native::global_pool().join(fa, fb) }
}

/// Splits `slice` into at most `max_workers` `unit_len`-aligned mutable sub-slices across
/// available pool tokens and invokes `f(unit_offset, sub_slice)`.
pub fn parallel_slices_mut<T: Send, F: Fn(usize, &mut [T]) + Sync>(slice: &mut [T], unit_len: usize, max_workers: usize, f: F) {
    #[cfg(target_arch = "wasm32")] { let _ = (unit_len, max_workers); if !slice.is_empty() { f(0, slice); } }
    #[cfg(not(target_arch = "wasm32"))] { native::global_pool().slices_mut(slice, unit_len, max_workers, &f); }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::native::{parse_budget, BuildPool};
    use std::panic::{catch_unwind, AssertUnwindSafe};

    fn kernel(i: usize, &x: &u64) -> u64 {
        (0..32u64).fold(x ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15), |h, s| h.rotate_left(13).wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ s)
    }

    #[test]
    fn bit_identical_outputs_across_budgets_1_2_6_16() {
        for (e, hw, w) in [(None, 16, 6), (None, 4, 4), (Some("1"), 16, 1), (Some("2"), 16, 2), (Some("16"), 16, 16), (Some("0"), 16, 1)] {
            assert_eq!(parse_budget(e, hw), w);
        }
        let inputs: Vec<u64> = (0..97u64).map(|k| k * 31 + 7).collect();
        let fill = |pool: &BuildPool| {
            let mut g = vec![0u64; 24 * 8];
            pool.slices_mut(&mut g, 8, 12, &|y0, b| b.chunks_mut(8).enumerate().for_each(|(r, row)| row.iter_mut().enumerate().for_each(|(x, c)| *c = kernel(y0 + r, &(x as u64)))));
            g
        };
        let p1 = BuildPool::with_budget(1);
        let (ref_map, ref_grid) = (p1.map_indexed(&inputs, &kernel), fill(&p1));
        for budget in [2usize, 6, 16] {
            let pool = BuildPool::with_budget(budget);
            assert_eq!((pool.map_indexed(&inputs, &kernel), fill(&pool), pool.available_tokens()), (ref_map.clone(), ref_grid.clone(), budget - 1));
        }
    }

    #[test]
    fn nested_calls_and_panics_never_deadlock_or_leak_tokens() {
        for budget in [1usize, 2, 4, 6] {
            let pool = BuildPool::with_budget(budget);
            let outer: Vec<u64> = (0..12).collect();
            let (l, r) = pool.join(
                || pool.map_indexed(&outer, &|i, &v| pool.map_indexed(&[v, v + 1, v + 2], &kernel).into_iter().fold(i as u64, u64::wrapping_add)),
                || {
                    let mut buf = vec![0u64; 15];
                    pool.slices_mut(&mut buf, 3, 5, &|u0, sub| {
                        let s = pool.map_indexed(&[1u64, 2, 3], &kernel);
                        sub.iter_mut().enumerate().for_each(|(k, slot)| *slot = s[k % 3].wrapping_add((u0 + k) as u64));
                    });
                    buf
                },
            );
            assert_eq!((l.len(), r.len(), pool.available_tokens()), (12, 15, budget - 1));
        }
        let pool = BuildPool::with_budget(6);
        let items: Vec<u64> = (0..24).collect();
        assert!(catch_unwind(AssertUnwindSafe(|| pool.map_indexed(&items, &|i, x| { assert!(i != 11, "boom"); kernel(i, x) }))).is_err());
        assert_eq!(pool.available_tokens(), 5);
        assert!(catch_unwind(AssertUnwindSafe(|| pool.join(|| -> u64 { panic!("boom") }, || kernel(3, &9)))).is_err());
        assert_eq!(pool.available_tokens(), 5);
        let mut data = vec![0u64; 32];
        assert!(catch_unwind(AssertUnwindSafe(|| pool.slices_mut(&mut data, 4, 6, &|u0, s| { assert!(u0 < 4, "boom"); s.fill(1); }))).is_err());
        assert_eq!((pool.available_tokens(), pool.map_indexed(&[10u64, 20], &kernel).len()), (5, 2));
    }
}
