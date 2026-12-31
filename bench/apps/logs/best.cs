// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in C# at its best: the fields are spans of the text, and a string is made
// only for a new route or host.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

sealed class Route(string name) {
    public string Name => name;
    public long Count, Errors, Total, Worst;
}

static class Program {
    static readonly string[] Two = [.. Enumerable.Range(0, 60).Select(i => i.ToString("00"))];

    static string Log(int size) {
        string[] methods = { "GET", "GET", "GET", "POST", "PUT", "DELETE" };
        string[] paths = { "/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health" };
        var text = new StringBuilder();
        long x = 1;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            long second = i * 86400 / size;
            string path = paths[x / 120 % 6];
            long roll = x / 7 % 100;
            int status = roll < 90 ? 200 : roll < 94 ? 404 : roll < 97 ? 500 : 503;
            long micros = 100 + x / 3 % 5000 + (status >= 500 ? 20000 : 0);
            text.Append($"2026-12-11T{Two[second / 3600]}:{Two[second / 60 % 60]}:{Two[second % 60]}Z host-{x % 20} {methods[x / 20 % 6]} {path}");
            if (path.StartsWith("/api/", StringComparison.Ordinal)) text.Append($"/{x / 720 % 100000}");
            text.Append($" {status} {micros}\n");
        }
        return text.ToString();
    }

    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        string text = Log(size);
        var routes = new Dictionary<string, Route>();
        var hosts = new Dictionary<string, long>();
        long[] hours = new long[24];
        var latencies = new List<long>();
        long errors = 0;
        var byKey = routes.GetAlternateLookup<ReadOnlySpan<char>>();
        var byHost = hosts.GetAlternateLookup<ReadOnlySpan<char>>();
        Span<char> room = stackalloc char[96];
        for (int at = 0, length; at < text.Length; at += length + 1) {
            ReadOnlySpan<char> line = text.AsSpan(at);
            length = line.IndexOf('\n');
            line = line[..length];
            // After the time, the host.
            ReadOnlySpan<char> rest = line[21..];
            int space = rest.IndexOf(' ');
            ReadOnlySpan<char> host = rest[..space];
            rest = rest[(space + 1)..];
            space = rest.IndexOf(' ');
            int end = space + 1 + rest[(space + 1)..].IndexOf(' ');
            scoped ReadOnlySpan<char> key = rest[..end];
            ReadOnlySpan<char> path = rest[(space + 1)..end];
            rest = rest[(end + 1)..];
            int last = path.LastIndexOf('/');
            if (path.Count('/') == 3) {
                int kept = space + 1 + last;
                key[..kept].CopyTo(room);
                "/:id".CopyTo(room[kept..]);
                key = room[..(kept + 4)];
            }
            space = rest.IndexOf(' ');
            int status = int.Parse(rest[..space]);
            long micros = long.Parse(rest[(space + 1)..]);
            if (!byKey.TryGetValue(key, out Route route)) {
                route = new Route(key.ToString());
                routes[route.Name] = route;
            }
            route.Count++;
            route.Total += micros;
            if (micros > route.Worst) route.Worst = micros;
            if (status >= 500) {
                route.Errors++;
                errors++;
                byHost.TryGetValue(host, out long seen);
                byHost[host] = seen + 1;
            }
            hours[(line[11] - '0') * 10 + line[12] - '0']++;
            latencies.Add(micros);
        }
        latencies.Sort();
        int n = latencies.Count;
        Console.WriteLine($"{n} {routes.Count} {errors} {latencies[n / 2]} {latencies[(int)((long)n * 99 / 100)]}");
        var busiest = new List<Route>(routes.Values);
        busiest.Sort((a, b) => a.Count != b.Count ? b.Count.CompareTo(a.Count) : string.CompareOrdinal(a.Name, b.Name));
        for (int i = 0; i < Math.Min(5, busiest.Count); i++) {
            Route r = busiest[i];
            Console.WriteLine($"{r.Name} {r.Count} {r.Errors} {r.Total / r.Count} {r.Worst}");
        }
        string worstHost = "";
        long worstCount = 0;
        foreach (var (host, c) in hosts) {
            if (c > worstCount || (c == worstCount && string.CompareOrdinal(host, worstHost) < 0)) {
                worstHost = host;
                worstCount = c;
            }
        }
        int hour = 0;
        for (int h = 0; h < 24; h++) {
            if (hours[h] > hours[hour]) hour = h;
        }
        Console.WriteLine($"{worstHost} {worstCount} {hour} {hours[hour]}");
    }
}
