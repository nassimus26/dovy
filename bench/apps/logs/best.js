// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in JavaScript at its best: the fields found in the text without a list
// for each line, and the latencies sorted as numbers.

const two = (n) => (n < 10 ? "0" + n : "" + n);
const div = (p, q) => Math.floor(p / q);

function step(x) {
    const p = x * 48271;
    return p - Math.floor(p / 2147483647) * 2147483647;
}

function log(size) {
    const methods = ["GET", "GET", "GET", "POST", "PUT", "DELETE"];
    const paths = ["/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health"];
    const lines = new Array(size);
    let x = 1;
    for (let i = 0; i < size; i++) {
        x = step(x);
        const second = div(i * 86400, size);
        const path = paths[div(x, 120) % 6];
        const roll = div(x, 7) % 100;
        const status = roll < 90 ? 200 : roll < 94 ? 404 : roll < 97 ? 500 : 503;
        const micros = 100 + div(x, 3) % 5000 + (status >= 500 ? 20000 : 0);
        const id = path.startsWith("/api/") ? `/${div(x, 720) % 100000}` : "";
        lines[i] = `2026-12-11T${two(div(second, 3600))}:${two(div(second, 60) % 60)}:${two(second % 60)}Z host-${x % 20} ${methods[div(x, 20) % 6]} ${path}${id} ${status} ${micros}`;
    }
    lines.push("");
    return lines.join("\n");
}

const size = process.argv.length > 2 ? parseInt(process.argv[2]) : 1000;
const text = log(size);
const routes = new Map();
const hosts = new Map();
const hours = new Array(24).fill(0);
const latencies = new Float64Array(size);
let errors = 0;
let at = 0;
for (let line = 0, next; line < text.length; line = next + 1) {
    next = text.indexOf("\n", line);
    const host = line + 21; // after the time
    const method = text.indexOf(" ", host) + 1;
    const path = text.indexOf(" ", method) + 1;
    const end = text.indexOf(" ", path);
    const last = text.indexOf(" ", end + 1);
    const slash = text.indexOf("/", path + 1);
    const third = slash < 0 || slash > end ? -1 : text.indexOf("/", slash + 1);
    const key = third < 0 || third > end ? text.slice(method, end) : text.slice(method, third) + "/:id";
    const status = +text.slice(end + 1, last);
    const micros = +text.slice(last + 1, next);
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
        const name = text.slice(host, method - 1);
        hosts.set(name, (hosts.get(name) ?? 0) + 1);
    }
    hours[text.charCodeAt(line + 11) * 10 + text.charCodeAt(line + 12) - 528]++;
    latencies[at++] = micros;
}
latencies.sort();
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
