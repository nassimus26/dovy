// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in Java, written as main.dovy is: split, a HashMap of route
// objects, a sorted array of latencies.

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

public class Main {
    static class Route {
        final String name;
        long count, errors, total, worst;

        Route(String name) {
            this.name = name;
        }
    }

    static String two(long n) {
        return n < 10 ? "0" + n : "" + n;
    }

    static String log(int size) {
        String[] methods = {"GET", "GET", "GET", "POST", "PUT", "DELETE"};
        String[] paths = {"/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health"};
        StringBuilder text = new StringBuilder();
        long x = 1;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647L;
            long second = i * 86400 / size;
            String path = paths[(int) (x / 120 % 6)];
            long roll = x / 7 % 100;
            int status = roll < 90 ? 200 : roll < 94 ? 404 : roll < 97 ? 500 : 503;
            long micros = 100 + x / 3 % 5000 + (status >= 500 ? 20000 : 0);
            text.append("2026-12-11T").append(two(second / 3600)).append(':').append(two(second / 60 % 60)).append(':')
                .append(two(second % 60)).append("Z host-").append(x % 20).append(' ');
            text.append(methods[(int) (x / 20 % 6)]);
            text.append(' ');
            text.append(path);
            if (path.startsWith("/api/")) text.append('/').append(x / 720 % 100000);
            text.append(' ').append(status).append(' ').append(micros).append('\n');
        }
        return text.toString();
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        String text = log(size);
        HashMap<String, Route> routes = new HashMap<>();
        HashMap<String, Long> hosts = new HashMap<>();
        long[] hours = new long[24];
        long[] latencies = new long[size];
        int n = 0;
        long errors = 0;
        for (String line : text.split("\n")) {
            if (line.isEmpty()) continue;
            String[] fields = line.split(" ");
            String[] parts = fields[3].split("/");
            String path = parts.length == 4 ? "/" + parts[1] + "/" + parts[2] + "/:id" : fields[3];
            String key = fields[2] + " " + path;
            int status = Integer.parseInt(fields[4]);
            long micros = Long.parseLong(fields[5]);
            Route route = routes.get(key);
            if (route == null) {
                route = new Route(key);
                routes.put(key, route);
            }
            route.count++;
            route.total += micros;
            if (micros > route.worst) route.worst = micros;
            if (status >= 500) {
                route.errors++;
                errors++;
                hosts.merge(fields[1], 1L, Long::sum);
            }
            hours[Integer.parseInt(fields[0].substring(11, 13))]++;
            latencies[n++] = micros;
        }
        Arrays.sort(latencies, 0, n);
        System.out.println(n + " " + routes.size() + " " + errors + " " + latencies[n / 2] + " " + latencies[(int) ((long) n * 99 / 100)]);
        List<Route> busiest = new ArrayList<>(routes.values());
        busiest.sort((a, b) -> a.count != b.count ? Long.compare(b.count, a.count) : a.name.compareTo(b.name));
        for (Route r : busiest.subList(0, Math.min(5, busiest.size()))) {
            System.out.println(r.name + " " + r.count + " " + r.errors + " " + r.total / r.count + " " + r.worst);
        }
        String worstHost = "";
        long worstCount = 0;
        for (Map.Entry<String, Long> e : hosts.entrySet()) {
            long c = e.getValue();
            if (c > worstCount || (c == worstCount && e.getKey().compareTo(worstHost) < 0)) {
                worstHost = e.getKey();
                worstCount = c;
            }
        }
        int hour = 0;
        for (int h = 0; h < 24; h++) {
            if (hours[h] > hours[hour]) hour = h;
        }
        System.out.println(worstHost + " " + worstCount + " " + hour + " " + hours[hour]);
    }
}
