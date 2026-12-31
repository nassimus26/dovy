// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in Java at its best: the fields found in the text without a list for
// each line.

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

class Main {
    static class Route {
        final String name;
        long count, errors, total, worst;

        Route(String name) {
            this.name = name;
        }
    }

    static final String[] TWO = new String[60];

    static {
        for (int i = 0; i < 60; i++) TWO[i] = i < 10 ? "0" + i : "" + i;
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
            text.append("2026-12-11T").append(TWO[(int) (second / 3600)]).append(':').append(TWO[(int) (second / 60 % 60)]).append(':')
                .append(TWO[(int) (second % 60)]).append("Z host-").append(x % 20).append(' ');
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
        for (int line = 0, next; line < text.length(); line = next + 1) {
            next = text.indexOf('\n', line);
            int host = line + 21;  // after the time
            int method = text.indexOf(' ', host) + 1;
            int path = text.indexOf(' ', method) + 1;
            int end = text.indexOf(' ', path);
            int last = text.indexOf(' ', end + 1);
            int second = text.indexOf('/', path + 1);
            int third = second < 0 || second > end ? -1 : text.indexOf('/', second + 1);
            String key = third < 0 || third > end ? text.substring(method, end) : text.substring(method, third) + "/:id";
            int status = Integer.parseInt(text, end + 1, last, 10);
            long micros = Long.parseLong(text, last + 1, next, 10);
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
                hosts.merge(text.substring(host, method - 1), 1L, Long::sum);
            }
            hours[Integer.parseInt(text, line + 11, line + 13, 10)]++;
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
