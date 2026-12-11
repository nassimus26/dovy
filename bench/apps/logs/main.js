// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in JavaScript, written as main.dovy is: split, a Map of route
// objects, a sorted array of latencies.

const two = (n) => (n < 10 ? "0" + n : "" + n);
const div = (p, q) => Math.floor(p / q);

function log(size) {
    const methods = ["GET", "GET", "GET", "POST", "PUT", "DELETE"];
    const paths = ["/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health"];
    const text = [];
    let x = 1;
    for (let i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        const second = div(i * 86400, size);
        const path = paths[div(x, 120) % 6];
        const roll = div(x, 7) % 100;
        const status = roll < 90 ? 200 : roll < 94 ? 404 : roll < 97 ? 500 : 503;
        const micros = 100 + div(x, 3) % 5000 + (status >= 500 ? 20000 : 0);
        text.push(`2026-12-11T${two(div(second, 3600))}:${two(div(second, 60) % 60)}:${two(second % 60)}Z host-${x % 20} `);
        text.push(methods[div(x, 20) % 6]);
        text.push(" ");
        text.push(path);
        if (path.startsWith("/api/")) text.push(`/${div(x, 720) % 100000}`);
        text.push(` ${status} ${micros}\n`);
    }
    return text.join("");
}

const size = process.argv.length > 2 ? parseInt(process.argv[2]) : 1000;
const text = log(size);
const routes = new Map();
const hosts = new Map();
const hours = new Array(24).fill(0);
const latencies = [];
let errors = 0;
for (const line of text.split("\n")) {
    if (line.length === 0) continue;
    const fields = line.split(" ");
    const parts = fields[3].split("/");
    const path = parts.length === 4 ? `/${parts[1]}/${parts[2]}/:id` : fields[3];
    const key = `${fields[2]} ${path}`;
    const status = parseInt(fields[4]);
    const micros = parseInt(fields[5]);
    let route = routes.get(key);
    if (route === undefined) {
        route = { name: key, count: 0, errors: 0, total: 0, worst: 0 };
        routes.set(key, route);
    }
    route.count++;
    route.total += micros;
    if (micros > route.worst) route.worst = micros;
    if (status >= 500) {
        route.errors++;
        errors++;
        hosts.set(fields[1], (hosts.get(fields[1]) ?? 0) + 1);
    }
    hours[parseInt(fields[0].slice(11, 13))]++;
    latencies.push(micros);
}
latencies.sort((a, b) => a - b);
const n = latencies.length;
console.log(`${n} ${routes.size} ${errors} ${latencies[div(n, 2)]} ${latencies[div(n * 99, 100)]}`);
const busiest = [...routes.values()].sort((a, b) => (a.count !== b.count ? b.count - a.count : a.name < b.name ? -1 : 1));
for (const r of busiest.slice(0, 5)) {
    console.log(`${r.name} ${r.count} ${r.errors} ${div(r.total, r.count)} ${r.worst}`);
}
let worstHost = "", worstCount = 0;
for (const [host, c] of hosts) {
    if (c > worstCount || (c === worstCount && host < worstHost)) {
        worstHost = host;
        worstCount = c;
    }
}
let hour = 0;
for (let h = 0; h < 24; h++) {
    if (hours[h] > hours[hour]) hour = h;
}
console.log(`${worstHost} ${worstCount} ${hour} ${hours[hour]}`);
