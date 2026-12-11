# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# logs in Python, written as main.dovy is: split, a dict of route objects,
# a sorted list of latencies.

import sys


class Route:
    def __init__(self, name):
        self.name = name
        self.count = 0
        self.errors = 0
        self.total = 0
        self.worst = 0


def log(size):
    methods = ["GET", "GET", "GET", "POST", "PUT", "DELETE"]
    paths = ["/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health"]
    text = []
    x = 1
    for i in range(size):
        x = x * 48271 % 2147483647
        second = i * 86400 // size
        path = paths[x // 120 % 6]
        roll = x // 7 % 100
        status = 200 if roll < 90 else 404 if roll < 94 else 500 if roll < 97 else 503
        micros = 100 + x // 3 % 5000 + (20000 if status >= 500 else 0)
        text.append(f"2026-12-11T{second // 3600:02d}:{second // 60 % 60:02d}:{second % 60:02d}Z host-{x % 20} ")
        text.append(methods[x // 20 % 6])
        text.append(" ")
        text.append(path)
        if path.startswith("/api/"):
            text.append(f"/{x // 720 % 100000}")
        text.append(f" {status} {micros}\n")
    return "".join(text)


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    text = log(size)
    routes = {}
    hosts = {}
    hours = [0] * 24
    latencies = []
    errors = 0
    for line in text.split("\n"):
        if not line:
            continue
        fields = line.split(" ")
        parts = fields[3].split("/")
        path = f"/{parts[1]}/{parts[2]}/:id" if len(parts) == 4 else fields[3]
        key = f"{fields[2]} {path}"
        status = int(fields[4])
        micros = int(fields[5])
        route = routes.get(key)
        if route is None:
            route = Route(key)
            routes[key] = route
        route.count += 1
        route.total += micros
        if micros > route.worst:
            route.worst = micros
        if status >= 500:
            route.errors += 1
            errors += 1
            hosts[fields[1]] = hosts.get(fields[1], 0) + 1
        hours[int(fields[0][11:13])] += 1
        latencies.append(micros)
    latencies.sort()
    n = len(latencies)
    print(n, len(routes), errors, latencies[n // 2], latencies[n * 99 // 100])
    busiest = sorted(routes.values(), key=lambda r: (-r.count, r.name))
    for r in busiest[:5]:
        print(r.name, r.count, r.errors, r.total // r.count, r.worst)
    worst_host, worst_count = "", 0
    for host, n in hosts.items():
        if n > worst_count or (n == worst_count and host < worst_host):
            worst_host, worst_count = host, n
    hour = 0
    for h in range(24):
        if hours[h] > hours[hour]:
            hour = h
    print(worst_host, worst_count, hour, hours[hour])


main()
