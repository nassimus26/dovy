// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// parcels in Java: the nine steps of main.dovy, with records, sealed
// interfaces and pattern matching, lambdas for the promotions, exceptions
// without a stack trace for the damaged lines, and one virtual thread per
// parcel.

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.locks.ReentrantLock;
import java.util.function.BiPredicate;
import java.util.function.Function;
import java.util.function.IntFunction;
import java.util.function.ToLongFunction;

public final class Main {
    static final int ZONES = 64, TARIFFS = 8, TOUR = 100, THREADS = 4, DEPOTS = 16, LISTED = 1000;
    static final long MOD = 1000000007;
    static final Path REPORT = Path.of("parcels.json");

    static final String[] WORDS = {
        "amber", "birch", "cedar", "delta", "ember", "fjord", "grove", "haven",
        "inlet", "jetty", "knoll", "larch", "maple", "north", "ocean", "prism",
        "quartz", "ridge", "stone", "thorn", "umber", "vista", "water", "xenon",
        "yield", "zephyr", "bridge", "castle", "garden", "harbor", "island", "meadow",
    };

    enum Service { STANDARD, EXPRESS, NIGHT, BULK }

    static final String[] SERVICES = {"standard", "express", "night", "bulk"};

    /** Numbers from a Lehmer generator, the same in every language. */
    static final class Dice {
        private long state;

        Dice(long state) { this.state = state; }

        int next(int n) {
            state = state * 48271 % 2147483647;
            return (int) state % n;
        }
    }

    static long mix(long check, long n) { return (check * 31 + n) % MOD; }

    // ------------------------------------------------------------ write

    static String writeOrders(int size) {
        int customers = size / 256 + 1;
        var out = new StringBuilder(size * 72 + 64);
        var dice = new Dice(1);
        for (int id = 0; id < size; id++) {
            String family = WORDS[dice.next(32)];
            int number = dice.next(customers);
            int zone = dice.next(ZONES);
            int grams = 100 + dice.next(29900);
            String service = SERVICES[dice.next(4)];
            int x = dice.next(10000);
            int y = dice.next(10000);
            String first = WORDS[dice.next(32)];
            String second = WORDS[dice.next(32)];
            int box = dice.next(1000);
            boolean quoted = dice.next(8) == 0;
            int damage = dice.next(40);
            out.append(id).append(';').append(family).append('-').append(number).append(';');
            out.append(damage == 3 ? zone + ZONES : zone).append(';').append(grams / 1000).append(damage == 1 ? 'x' : '.');
            out.append((char) ('0' + grams / 100 % 10)).append((char) ('0' + grams / 10 % 10)).append((char) ('0' + grams % 10));
            out.append(';').append(damage == 2 ? "rocket" : service);
            if (damage != 0) {
                out.append(';').append(x).append(';').append(y).append(';');
                if (quoted) {
                    out.append('"').append(first).append(" \"\"").append(second).append("\"\"; box").append(box).append('"');
                } else {
                    out.append(first).append(' ').append(second).append(" box").append(box);
                }
            }
            out.append('\n');
        }
        return out.toString();
    }

    // ------------------------------------------------------------ parse

    static final class Order {
        final int id, zone, grams, x, y;
        final String customer, note;
        final Service service;
        int account;

        Order(int id, String customer, int zone, int grams, Service service, int x, int y, String note) {
            this.id = id;
            this.customer = customer;
            this.zone = zone;
            this.grams = grams;
            this.service = service;
            this.x = x;
            this.y = y;
            this.note = note;
        }
    }

    enum Kind { MISSING, NUMBER, SERVICE, ZONE }

    /** What is wrong with a line: made once, without a stack trace. */
    static final class Damage extends Exception {
        static final Damage MISSING = new Damage(Kind.MISSING), NUMBER = new Damage(Kind.NUMBER);
        static final Damage SERVICE = new Damage(Kind.SERVICE), ZONE = new Damage(Kind.ZONE);
        private static final long serialVersionUID = 1;
        final Kind kind;

        private Damage(Kind kind) {
            super(kind.name(), null, false, false);
            this.kind = kind;
        }
    }

    static final class Reader {
        private final String text;
        int at;

        Reader(String text) { this.text = text; }

        private String field() throws Damage {
            int start = at, i = start;
            char c;
            while ((c = text.charAt(i)) != ';' && c != '\n') i++;
            at = i;
            if (i == start) throw Damage.MISSING;
            if (c == ';') at = i + 1;
            return text.substring(start, i);
        }

        private int number(char end) throws Damage {
            int i = at, n = 0;
            char c;
            while ((c = text.charAt(i)) >= '0' && c <= '9') {
                n = n * 10 + (c - '0');
                i++;
            }
            if (i == at) throw c == '\n' ? Damage.MISSING : Damage.NUMBER;
            at = i;
            if (c != end) throw Damage.NUMBER;
            at = i + 1;
            return n;
        }

        /** The last field: the rest of the line, or a quoted text. */
        private String note() {
            int start = at;
            if (text.charAt(start) != '"') {
                at = text.indexOf('\n', start);
                return text.substring(start, at);
            }
            var out = new StringBuilder(32);
            at++;
            while (true) {
                int end = text.indexOf('"', at);
                out.append(text, at, end);
                at = end + 1;
                if (text.charAt(at) != '"') return out.toString();
                out.append('"');
                at++;
            }
        }

        Order order() throws Damage {
            int id = number(';');
            String customer = field();
            int zone = number(';');
            if (zone >= ZONES) throw Damage.ZONE;
            int grams = number('.') * 1000 + number(';');
            Service service = switch (field()) {
                case "standard" -> Service.STANDARD;
                case "express" -> Service.EXPRESS;
                case "night" -> Service.NIGHT;
                case "bulk" -> Service.BULK;
                default -> throw Damage.SERVICE;
            };
            int x = number(';');
            int y = number(';');
            return new Order(id, customer, zone, grams, service, x, y, note());
        }

        void nextLine() { at = text.indexOf('\n', at) + 1; }
    }

    static Order[] parseOrders(String text, int size) {
        var orders = new ArrayList<Order>(size);
        int[] bad = new int[4];
        long grams = 0, noted = 0;
        var reader = new Reader(text);
        while (reader.at < text.length()) {
            try {
                Order o = reader.order();
                grams += o.grams;
                noted += o.note.length();
                orders.add(o);
            } catch (Damage d) {
                bad[d.kind.ordinal()]++;
            }
            reader.nextLine();
        }
        System.out.println("parse " + orders.size() + " " + bad[0] + " " + bad[1] + " " + bad[2] + " " + bad[3] + " " + grams + " " + noted);
        return orders.toArray(new Order[0]);
    }

    // ------------------------------------------------------------ group

    static final class Account {
        final String name;
        final int index;
        int orders;
        long grams, zones;

        Account(String name, int index) {
            this.name = name;
            this.index = index;
        }
    }

    record Lane(int zone, Service service) {
        @Override
        public int hashCode() { return zone * 31 + service.ordinal(); }
    }

    /** A count that a map holds and that changes in place. */
    static final class Count {
        long n;
    }

    /** Sums the amount of every element under its key. */
    static <T, K> HashMap<K, Count> tally(T[] items, Function<T, K> key, ToLongFunction<T> amount) {
        var sums = new HashMap<K, Count>();
        for (T item : items) sums.computeIfAbsent(key.apply(item), _ -> new Count()).n += amount.applyAsLong(item);
        return sums;
    }

    static Account[] groupOrders(Order[] orders) {
        var accounts = new ArrayList<Account>();
        var byName = new HashMap<String, Account>();
        for (Order o : orders) {
            Account a = byName.get(o.customer);
            if (a == null) {
                a = new Account(o.customer, accounts.size());
                accounts.add(a);
                byName.put(o.customer, a);
            }
            a.orders++;
            a.grams += o.grams;
            a.zones |= 1L << o.zone;
            o.account = a.index;
        }
        int visited = 0;
        for (Account a : accounts) visited += Long.bitCount(a.zones);

        var zones = tally(orders, o -> o.zone, o -> o.grams);
        var none = new Count();
        int top = 0;
        for (int z = 0; z < ZONES; z++) if (zones.getOrDefault(z, none).n > zones.getOrDefault(top, none).n) top = z;
        var lanes = tally(orders, o -> new Lane(o.zone, o.service), _ -> 1);
        long busiest = 0;
        for (Count n : lanes.values()) busiest = Math.max(busiest, n.n);

        var words = new HashMap<String, Count>();
        var cells = new HashSet<Integer>();
        for (Order o : orders) {
            String note = o.note;
            for (int from = 0; from <= note.length();) {
                int to = note.indexOf(' ', from);
                if (to < 0) to = note.length();
                words.computeIfAbsent(note.substring(from, to), _ -> new Count()).n++;
                from = to + 1;
            }
            cells.add(o.x / 50 * 200 + o.y / 50);
        }
        String word = "";
        long uses = 0;
        for (var e : words.entrySet()) {
            long n = e.getValue().n;
            if (n > uses || n == uses && e.getKey().compareTo(word) < 0) {
                word = e.getKey();
                uses = n;
            }
        }
        System.out.println("group " + accounts.size() + " " + visited + " " + top + " " + zones.getOrDefault(top, none).n + " "
            + lanes.size() + " " + busiest + " " + words.size() + " " + word + " " + uses + " " + cells.size());
        return accounts.toArray(new Account[0]);
    }

    // ------------------------------------------------------------ price

    /** What a rule makes of a price in cents. */
    interface Rule {
        long apply(Order o, long cents);
    }

    record Base(long[] prices) implements Rule {
        public long apply(Order o, long cents) { return cents + prices[o.service.ordinal()]; }
    }

    record Weight(long free, long perKilo) implements Rule {
        public long apply(Order o, long cents) { return o.grams > free ? cents + (o.grams - free) * perKilo / 1000 : cents; }
    }

    record Distance(long x, long y, long per100) implements Rule {
        public long apply(Order o, long cents) { return cents + (Math.abs(o.x - x) + Math.abs(o.y - y)) * per100 / 100; }
    }

    record Surcharge(long[] zones) implements Rule {
        public long apply(Order o, long cents) { return cents + zones[o.zone]; }
    }

    record Loyalty(Account[] accounts, long from, long percent) implements Rule {
        public long apply(Order o, long cents) {
            return accounts[o.account].orders >= from ? cents - cents * percent / 100 : cents;
        }
    }

    interface Promotion {
        long apply(Order o, long cents);

        /** One promotion that does what this one does, then the other. */
        default Promotion then(Promotion second) { return (o, cents) -> second.apply(o, apply(o, cents)); }
    }

    static Promotion everyNth(int n, int percent) { return (o, cents) -> o.id % n == 0 ? cents - cents * percent / 100 : cents; }

    static Promotion heavy(int from, int percent) { return (o, cents) -> o.grams > from ? cents - cents * percent / 100 : cents; }

    static Promotion roundUp(int step) { return (_, cents) -> (cents + step - 1) / step * step; }

    static long priceAll(Order[] orders, Rule[] rules, Promotion promotion, long[] best) {
        long sum = 0;
        for (int i = 0; i < orders.length; i++) {
            Order o = orders[i];
            long cents = 0;
            for (Rule rule : rules) cents = rule.apply(o, cents);
            cents = promotion.apply(o, cents);
            sum += cents;
            best[i] = Math.min(best[i], cents);
        }
        return sum;
    }

    static long[] priceOrders(Order[] orders, Account[] accounts) {
        long[] best = new long[orders.length];
        Arrays.fill(best, 1L << 40);
        long check = 0;
        for (int t = 0; t < TARIFFS; t++) {
            long[] surcharges = new long[ZONES];
            for (int z = 0; z < ZONES; z++) surcharges[z] = (z * 37 + t * 11) % 90;
            var rules = new ArrayList<Rule>(List.of(
                new Base(new long[] {400 + 10 * t, 900 - 20 * t, 1200 - 30 * t, 300 + 15 * t}),
                new Weight(1000 + 500 * t, 80 + 5 * t),
                new Distance(1400 * t, 10000 - 1400 * t, 12 + t),
                new Surcharge(surcharges)));
            if (t % 2 == 1) rules.add(new Loyalty(accounts, 4 + t, 3 + t));
            Promotion promotion = everyNth(7 + t, 10).then(heavy(20000 - 500 * t, 5)).then(roundUp(5));
            check = mix(check, priceAll(orders, rules.toArray(new Rule[0]), promotion, best));
        }
        System.out.println("price " + Arrays.stream(best).sum() + " " + check);
        return best;
    }

    // ------------------------------------------------------------ sort

    record Ranked(int zone, long cents, int id, int at) {}

    record Load(int grams, int id) {}

    /** A binary heap whose first element is the one `before` puts first. */
    static final class Heap<T> {
        private final BiPredicate<T, T> before;
        private final Object[] items;
        private int n;

        Heap(int capacity, BiPredicate<T, T> before) {
            this.before = before;
            items = new Object[capacity];
        }

        @SuppressWarnings("unchecked")
        T at(int i) { return (T) items[i]; }

        void push(T item) {
            int i = n++;
            while (i > 0 && before.test(item, at((i - 1) / 2))) {
                items[i] = items[(i - 1) / 2];
                i = (i - 1) / 2;
            }
            items[i] = item;
        }

        T pop() {
            T first = at(0), last = at(--n);
            int i = 0;
            for (int child; (child = 2 * i + 1) < n; i = child) {
                if (child + 1 < n && before.test(at(child + 1), at(child))) child++;
                if (!before.test(at(child), last)) break;
                items[i] = items[child];
            }
            items[i] = last;
            return first;
        }
    }

    /** The k elements that `before` puts last, the first of them first. */
    static <T> List<T> largest(int n, int k, IntFunction<T> item, BiPredicate<T, T> before) {
        var heap = new Heap<T>(k, before);
        for (int i = 0; i < n; i++) {
            T v = item.apply(i);
            if (heap.n < k) {
                heap.push(v);
            } else if (before.test(heap.at(0), v)) {
                heap.pop();
                heap.push(v);
            }
        }
        var out = new ArrayList<T>(k);
        while (heap.n > 0) out.add(heap.pop());
        return out;
    }

    static Ranked[] sortOrders(Order[] orders, long[] prices, Account[] accounts) {
        var ranked = new Ranked[orders.length];
        for (int i = 0; i < orders.length; i++) ranked[i] = new Ranked(orders[i].zone, prices[i], orders[i].id, i);
        Arrays.sort(ranked, (a, b) ->
            a.zone != b.zone ? Integer.compare(a.zone, b.zone) : a.cents != b.cents ? Long.compare(b.cents, a.cents) : Integer.compare(a.id, b.id));
        long check = 0, names = 0, heaviest = 0, loyal = 0;
        for (Ranked r : ranked) check = mix(check, r.id);
        Account[] byName = accounts.clone();
        Arrays.sort(byName, Comparator.comparing(a -> a.name));
        for (Account a : byName) names = mix(names, a.index);
        for (Load l : largest(orders.length, 1000, i -> new Load(orders[i].grams, orders[i].id),
                (a, b) -> a.grams < b.grams || a.grams == b.grams && a.id < b.id)) heaviest = mix(heaviest, l.id);
        for (Account a : largest(accounts.length, 1000, i -> accounts[i],
                (a, b) -> a.grams < b.grams || a.grams == b.grams && a.index < b.index)) loyal = mix(loyal, a.index);
        System.out.println("sort " + check + " " + names + " " + heaviest + " " + loyal);
        return ranked;
    }

    // ------------------------------------------------------------ index

    static final class Node {
        long key;
        int at;
        Node left, right;

        Node(long key, int at) {
            this.key = key;
            this.at = at;
        }
    }

    static final class Tree {
        Node root;

        /** Adds a node and gives its depth. */
        int insert(long key, int at) {
            var fresh = new Node(key, at);
            if (root == null) {
                root = fresh;
                return 1;
            }
            Node n = root;
            for (int depth = 2;; depth++) {
                Node next = key < n.key ? n.left : n.right;
                if (next == null) {
                    if (key < n.key) n.left = fresh;
                    else n.right = fresh;
                    return depth;
                }
                n = next;
            }
        }

        Node find(long key) {
            Node n = root;
            while (n != null && n.key != key) n = key < n.key ? n.left : n.right;
            return n;
        }

        boolean remove(long key) {
            Node parent = null, n = root;
            while (n != null && n.key != key) {
                parent = n;
                n = key < n.key ? n.left : n.right;
            }
            if (n == null) return false;
            if (n.left != null && n.right != null) {
                // The smallest of the right side takes this node's place.
                Node above = n, least = n.right;
                while (least.left != null) {
                    above = least;
                    least = least.left;
                }
                n.key = least.key;
                n.at = least.at;
                if (above == n) above.right = least.right;
                else above.left = least.right;
                return true;
            }
            Node child = n.left != null ? n.left : n.right;
            if (parent == null) root = child;
            else if (parent.left == n) parent.left = child;
            else parent.right = child;
            return true;
        }
    }

    static long walk(Node n, long check) { return n == null ? check : walk(n.right, mix(walk(n.left, check), n.at)); }

    static long keyOf(long id) { return id * 2654435761L % 4294967296L; }

    static void indexOrders(Order[] orders, int size) {
        var tree = new Tree();
        int depth = 0, found = 0, removed = 0;
        long sum = 0;
        for (int i = 0; i < orders.length; i++) depth = Math.max(depth, tree.insert(keyOf(orders[i].id), i));
        for (int q = 0; q < 2 * size; q++) {
            Node n = tree.find(keyOf(q));
            if (n != null) {
                found++;
                sum += n.at;
            }
        }
        for (int q = 0; q < size; q += 2) if (tree.remove(keyOf(q))) removed++;
        System.out.println("index " + depth + " " + found + " " + sum + " " + removed + " " + walk(tree.root, 0));
    }

    // ------------------------------------------------------------ route

    record Tour(long millis, long check) {}

    /** The stops of one tour: their places and ids, side by side. */
    static final class Stops {
        final int[] x, y, id;

        Stops(int n) {
            x = new int[n];
            y = new int[n];
            id = new int[n];
        }

        void swap(int i, int j) {
            int a = x[i], b = y[i], c = id[i];
            x[i] = x[j];
            y[i] = y[j];
            id[i] = id[j];
            x[j] = a;
            y[j] = b;
            id[j] = c;
        }
    }

    static final int HUB = 5000;

    static double between(int ax, int ay, int bx, int by) {
        int dx = ax - bx, dy = ay - by;
        return Math.sqrt(dx * dx + dy * dy);
    }

    /**
     * The stops from the hub and back: each time the nearest one next, then
     * pairs of legs crossed over while that makes the tour shorter.
     */
    static Tour plan(Stops s) {
        int[] x = s.x, y = s.y;
        int n = x.length, fx = HUB, fy = HUB;
        for (int i = 0; i < n; i++) {
            int best = i, least = Integer.MAX_VALUE;
            for (int j = i; j < n; j++) {
                int dx = x[j] - fx, dy = y[j] - fy, d = dx * dx + dy * dy;
                if (d < least) {
                    least = d;
                    best = j;
                }
            }
            s.swap(i, best);
            fx = x[i];
            fy = y[i];
        }
        boolean better = true;
        for (int pass = 0; better && pass < 4; pass++) {
            better = false;
            for (int i = 0; i < n - 1; i++) {
                int ax = i == 0 ? HUB : x[i - 1], ay = i == 0 ? HUB : y[i - 1], bx = x[i], by = y[i];
                double ab = between(ax, ay, bx, by);
                for (int j = i + 1; j < n; j++) {
                    int cx = x[j], cy = y[j], dx = j + 1 == n ? HUB : x[j + 1], dy = j + 1 == n ? HUB : y[j + 1];
                    if (between(ax, ay, cx, cy) + between(bx, by, dx, dy) < ab + between(cx, cy, dx, dy) - 0.0000001) {
                        for (int l = i, r = j; l < r; l++, r--) s.swap(l, r);
                        bx = cx;
                        by = cy;
                        ab = between(ax, ay, bx, by);
                        better = true;
                    }
                }
            }
        }
        double length = 0;
        long check = 0;
        fx = fy = HUB;
        for (int i = 0; i < n; i++) {
            length += between(fx, fy, x[i], y[i]);
            check = mix(check, s.id[i]);
            fx = x[i];
            fy = y[i];
        }
        length += between(fx, fy, HUB, HUB);
        return new Tour((long) Math.floor(length * 1000), check);
    }

    static void routeOrders(Order[] orders, Ranked[] ranked) throws InterruptedException {
        var tours = new ArrayList<Stops>();
        for (int start = 0, end; start < ranked.length; start = end) {
            end = start + 1;
            while (end < ranked.length && end - start < TOUR && ranked[end].zone == ranked[start].zone) end++;
            var stops = new Stops(end - start);
            for (int i = start; i < end; i++) {
                Order o = orders[ranked[i].at];
                stops.x[i - start] = o.x;
                stops.y[i - start] = o.y;
                stops.id[i - start] = o.id;
            }
            tours.add(stops);
        }
        var plans = new Tour[tours.size()];
        var next = new AtomicInteger();
        var workers = new Thread[THREADS];
        for (int w = 0; w < THREADS; w++) {
            workers[w] = Thread.ofPlatform().start(() -> {
                for (int i; (i = next.getAndIncrement()) < plans.length;) plans[i] = plan(tours.get(i));
            });
        }
        for (Thread w : workers) w.join();
        long millis = 0, check = 0;
        for (Tour p : plans) {
            millis += p.millis;
            check = mix(check, p.check);
        }
        System.out.println("route " + plans.length + " " + millis + " " + check);
    }

    // ------------------------------------------------------------ track

    enum State { BOOKED, LOADED, MOVING, HELD, DELIVERED }

    record Arrival(int minutes, boolean delivered) {}

    static final class Depot {
        private final ReentrantLock lock = new ReentrantLock();
        long parcels, minutes;

        void pass(int late) {
            lock.lock();
            try {
                parcels++;
                minutes += late;
            } finally {
                lock.unlock();
            }
        }
    }

    /** What happens to a parcel in at most 24 scans. */
    static Arrival journey(int id) {
        var dice = new Dice(id + 1);
        State state = State.BOOKED;
        int minutes = 0;
        for (int k = 0; k < 24 && state != State.DELIVERED; k++) {
            int roll = dice.next(240), event = roll % 4;
            minutes += roll / 4;
            state = switch (state) {
                case BOOKED -> event == 0 ? State.BOOKED : State.LOADED;
                case LOADED -> event == 1 ? State.HELD : State.MOVING;
                case MOVING -> event == 3 ? State.HELD : event == 2 ? State.DELIVERED : State.MOVING;
                case HELD -> {
                    minutes += 30;
                    yield State.MOVING;
                }
                case DELIVERED -> State.DELIVERED;
            };
        }
        return new Arrival(minutes, state == State.DELIVERED);
    }

    static void trackOrders(Order[] orders) throws InterruptedException {
        var depots = new Depot[DEPOTS];
        Arrays.setAll(depots, _ -> new Depot());
        var arrivals = new ArrayBlockingQueue<Arrival>(1024);
        Thread start = Thread.startVirtualThread(() -> {
            for (Order o : orders) {
                int id = o.id;
                Depot depot = depots[o.zone % DEPOTS];
                Thread.startVirtualThread(() -> {
                    Arrival a = journey(id);
                    depot.pass(a.minutes);
                    try {
                        arrivals.put(a);
                    } catch (InterruptedException e) {
                        Thread.currentThread().interrupt();
                    }
                });
            }
        });
        long minutes = 0, spread = 0, check = 0;
        int longest = 0, delivered = 0;
        int[] hours = new int[64];
        for (int i = 0; i < orders.length; i++) {
            Arrival a = arrivals.take();
            minutes += a.minutes;
            longest = Math.max(longest, a.minutes);
            if (a.delivered) delivered++;
            hours[a.minutes / 60]++;
        }
        start.join();
        for (int n : hours) spread = mix(spread, n);
        for (Depot d : depots) check = mix(check, d.parcels * 1000003 + d.minutes);
        System.out.println("track " + minutes + " " + longest + " " + delivered + " " + spread + " " + check);
    }

    // ------------------------------------------------------------ report

    sealed interface Json {}

    record Flag(boolean on) implements Json {}

    record Number(long n) implements Json {}

    record Text(String s) implements Json {}

    record Array(List<Json> items) implements Json {}

    record Object_(List<Field> fields) implements Json {}

    record Field(String key, Json item) {}

    static void writeText(String s, StringBuilder out) {
        out.append('"');
        int start = 0;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') {
                out.append(s, start, i).append('\\');
                start = i;
            }
        }
        out.append(s, start, s.length()).append('"');
    }

    static void writeJson(Json v, StringBuilder out) {
        switch (v) {
            case Flag(boolean on) -> out.append(on);
            case Number(long n) -> out.append(n);
            case Text(String s) -> writeText(s, out);
            case Array(List<Json> items) -> {
                out.append('[');
                for (int i = 0; i < items.size(); i++) {
                    if (i > 0) out.append(',');
                    writeJson(items.get(i), out);
                }
                out.append(']');
            }
            case Object_(List<Field> fields) -> {
                out.append('{');
                for (int i = 0; i < fields.size(); i++) {
                    if (i > 0) out.append(',');
                    Field f = fields.get(i);
                    writeText(f.key, out);
                    out.append(':');
                    writeJson(f.item, out);
                }
                out.append('}');
            }
        }
    }

    static final class JsonReader {
        private final String text;
        private int at;

        JsonReader(String text) { this.text = text; }

        private char peek() { return at < text.length() ? text.charAt(at) : 0; }

        private IOException bad() { return new IOException("not JSON at byte " + at); }

        private void expect(char c) throws IOException {
            if (peek() != c) throw bad();
            at++;
        }

        private String string() throws IOException {
            expect('"');
            int start = at;
            StringBuilder out = null;
            while (true) {
                char c = peek();
                if (c == '"') {
                    String part = text.substring(start, at++);
                    return out == null ? part : out.append(part).toString();
                }
                if (at >= text.length()) throw bad();
                if (c == '\\') {
                    if (out == null) out = new StringBuilder(32);
                    out.append(text, start, at);
                    start = ++at;
                }
                at++;
            }
        }

        private Json word(String w, boolean on) throws IOException {
            if (!text.startsWith(w, at)) throw bad();
            at += w.length();
            return new Flag(on);
        }

        Json value() throws IOException {
            switch (peek()) {
                case '{' -> {
                    at++;
                    var fields = new ArrayList<Field>(5);
                    while (true) {
                        String key = string();
                        expect(':');
                        fields.add(new Field(key, value()));
                        if (peek() != ',') break;
                        at++;
                    }
                    expect('}');
                    return new Object_(fields);
                }
                case '[' -> {
                    at++;
                    var items = new ArrayList<Json>();
                    if (peek() != ']') {
                        items.add(value());
                        while (peek() == ',') {
                            at++;
                            items.add(value());
                        }
                    }
                    expect(']');
                    return new Array(items);
                }
                case '"' -> {
                    return new Text(string());
                }
                case 't' -> {
                    return word("true", true);
                }
                case 'f' -> {
                    return word("false", false);
                }
                default -> {
                    int start = at;
                    long n = 0;
                    for (char c; (c = peek()) >= '0' && c <= '9'; at++) n = n * 10 + (c - '0');
                    if (at == start) throw bad();
                    return new Number(n);
                }
            }
        }
    }

    static final class Totals {
        long values, numbers, texts, flags;

        void count(Json v) {
            values++;
            switch (v) {
                case Flag(boolean on) -> flags += on ? 1 : 0;
                case Number(long n) -> numbers += n;
                case Text(String s) -> texts += s.length();
                case Array(List<Json> items) -> {
                    for (Json item : items) count(item);
                }
                case Object_(List<Field> fields) -> {
                    for (Field f : fields) count(f.item);
                }
            }
        }
    }

    static void reportOrders(Order[] orders, Ranked[] ranked) throws IOException {
        var zones = new ArrayList<Json>();
        var parcels = new ArrayList<Json>();
        long cents = 0;
        for (int i = 0; i < ranked.length; i++) {
            Ranked r = ranked[i];
            Order o = orders[r.at];
            cents += r.cents;
            if (parcels.size() < LISTED) {
                parcels.add(new Object_(List.of(
                    new Field("id", new Number(o.id)),
                    new Field("customer", new Text(o.customer)),
                    new Field("cents", new Number(r.cents)),
                    new Field("heavy", new Flag(o.grams > 20000)),
                    new Field("note", new Text(o.note)))));
            }
            if (i + 1 == ranked.length || ranked[i + 1].zone != r.zone) {
                zones.add(new Object_(List.of(
                    new Field("zone", new Number(r.zone)),
                    new Field("cents", new Number(cents)),
                    new Field("parcels", new Array(parcels)))));
                parcels = new ArrayList<>();
                cents = 0;
            }
        }
        var out = new StringBuilder();
        writeJson(new Array(zones), out);
        Files.writeString(REPORT, out, StandardCharsets.UTF_8);
        String text = Files.readString(REPORT, StandardCharsets.UTF_8);
        Files.delete(REPORT);
        var totals = new Totals();
        totals.count(new JsonReader(text).value());
        System.out.println("report " + text.length() + " " + totals.values + " " + totals.numbers + " " + totals.texts + " " + totals.flags);
    }

    // ------------------------------------------------------------

    static long last = System.nanoTime();

    static void lap(String step) {
        long now = System.nanoTime();
        System.err.println(step + " " + (now - last) / 1000);
        last = now;
    }

    public static void main(String[] args) throws Exception {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        last = System.nanoTime();
        String text = writeOrders(size);
        System.out.println("write " + text.length());
        lap("write");
        Order[] orders = parseOrders(text, size);
        lap("parse");
        Account[] accounts = groupOrders(orders);
        lap("group");
        long[] prices = priceOrders(orders, accounts);
        lap("price");
        Ranked[] ranked = sortOrders(orders, prices, accounts);
        lap("sort");
        indexOrders(orders, size);
        lap("index");
        routeOrders(orders, ranked);
        lap("route");
        trackOrders(orders);
        lap("track");
        reportOrders(orders, ranked);
        lap("report");
    }
}
