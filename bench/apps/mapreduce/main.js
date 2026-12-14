// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in JavaScript, written as main.dovy is: SIZE numbers split
// into four equal ranges, one worker thread each (worker_threads). A worker
// tests each of its numbers for primality by trial division and counts the
// primes per bucket in a Map of its own, which it posts back; the main
// thread merges the four maps. The numbers stay below 2^53, so plain
// numbers hold them exactly.

const { Worker, isMainThread, parentPort, workerData } = require("worker_threads");

const WORKERS = 4;
const BUCKETS = 5000;

function isPrime(v) {
    if (v < 2) return false;
    if (v % 2 === 0) return v === 2;
    for (let d = 3; d * d <= v; d += 2) if (v % d === 0) return false;
    return true;
}

function work(lo, hi) {
    const counts = new Map();
    for (let i = lo; i < hi; i++) {
        const x = ((i + 1) * 2654435761) % 4294967291;
        if (isPrime(x % 100000000)) {
            const key = x % BUCKETS;
            counts.set(key, (counts.get(key) || 0) + 1);
        }
    }
    return counts;
}

if (isMainThread) {
    const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
    const jobs = [];
    for (let w = 0; w < WORKERS; w++) {
        const lo = Math.floor((w * size) / WORKERS);
        const hi = Math.floor(((w + 1) * size) / WORKERS);
        jobs.push(new Promise((resolve, reject) => {
            const worker = new Worker(__filename, { workerData: { lo, hi } });
            worker.once("message", resolve);
            worker.once("error", reject);
        }));
    }
    Promise.all(jobs).then((parts) => {
        const merged = new Map();
        for (const part of parts) for (const [key, n] of part) merged.set(key, (merged.get(key) || 0) + n);
        let primes = 0, best = 0, check = 0;
        for (const n of merged.values()) {
            primes += n;
            if (n > best) best = n;
        }
        const keys = [...merged.keys()].sort((a, b) => a - b);
        for (const key of keys) check = (check * 31 + key * merged.get(key)) % 1000000007;
        console.log(`${merged.size} ${primes} ${best} ${check}`);
    });
} else {
    parentPort.postMessage(work(workerData.lo, workerData.hi));
}
