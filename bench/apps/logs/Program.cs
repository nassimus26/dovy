// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in C#, written as main.dovy is: Split, a Dictionary of route
// objects, a sorted list of latencies.

using System;
using System.Collections.Generic;
using System.Text;

sealed class Route(string name) {
    public string Name => name;
    public long Count, Errors, Total, Worst;
}

static class Program {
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
            text.Append($"2026-12-11T{second / 3600:00}:{second / 60 % 60:00}:{second % 60:00}Z host-{x % 20} ");
            text.Append(methods[x / 20 % 6]);
            text.Append(' ');
            text.Append(path);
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
        foreach (string line in text.Split('\n')) {
            if (line.Length == 0) continue;
            string[] fields = line.Split(' ');
            string[] parts = fields[3].Split('/');
            string path = parts.Length == 4 ? $"/{parts[1]}/{parts[2]}/:id" : fields[3];
            string key = $"{fields[2]} {path}";
            int status = int.Parse(fields[4]);
            long micros = long.Parse(fields[5]);
            if (!routes.TryGetValue(key, out Route route)) {
                route = new Route(key);
                routes[key] = route;
            }
            route.Count++;
            route.Total += micros;
            if (micros > route.Worst) route.Worst = micros;
            if (status >= 500) {
                route.Errors++;
                errors++;
                hosts[fields[1]] = hosts.GetValueOrDefault(fields[1]) + 1;
            }
            hours[int.Parse(fields[0].AsSpan(11, 2))]++;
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
