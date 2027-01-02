// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Work done for each function of a lowered program by itself, on several
//! threads. The results come back in the order of the functions, so what a
//! pass makes of them does not depend on how many threads there were.

/// Programs with fewer functions are read on the thread that asks.
const FEW: usize = 512;

/// The stack of each thread, that of the thread the compiler runs on.
const STACK: usize = 1 << 30;

/// `one(i)` for each `i` below `count`, in order. `DOVY_THREADS=1` keeps
/// to one thread.
pub(crate) fn in_order<T: Send>(count: usize, one: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let asked = std::env::var("DOVY_THREADS").ok().and_then(|v| v.parse::<usize>().ok());
    let threads = asked.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get())).clamp(1, 8);
    if threads == 1 || count < FEW {
        return (0..count).map(one).collect();
    }
    let size = count.div_ceil(threads);
    let one = &one;
    std::thread::scope(|scope| {
        let parts: Vec<_> = (0..threads)
            .map(|t| {
                let part = (t * size).min(count)..((t + 1) * size).min(count);
                std::thread::Builder::new()
                    .stack_size(STACK)
                    .spawn_scoped(scope, move || part.map(one).collect::<Vec<T>>())
                    .expect("a thread of the compiler could not start")
            })
            .collect();
        let mut out = Vec::with_capacity(count);
        for part in parts {
            // A failure there is this pass's failure.
            out.extend(part.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
        }
        out
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn results_are_in_the_order_of_the_items() {
        for count in [0, 1, 511, 512, 513, 4099] {
            let got = super::in_order(count, |i| i * 3);
            assert_eq!(got, (0..count).map(|i| i * 3).collect::<Vec<_>>());
        }
    }
}
