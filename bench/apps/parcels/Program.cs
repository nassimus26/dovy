// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// parcels in C#: the nine steps of main.dovy, with structs, generic
// delegates, interfaces for the rules and records for the JSON values, and
// one Task per parcel. A damaged line is a result, not an exception, as C#
// programs do where failures are common.

#nullable enable

using System;
using System.Collections.Generic;
using System.IO;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Channels;
using System.Threading.Tasks;

enum Service { Standard, Express, Night, Bulk }

// Numbers from a Lehmer generator, the same in every language.
struct Dice(long state) {
    private ulong state = (ulong)state;

    public int Next(int n) {
        state = state * 48271 % 2147483647;
        return (int)((uint)state % (uint)n);
    }
}

// ---------------------------------------------------------------- parse

struct Order {
    public string Customer, Note;
    public int Id, Zone, Grams, X, Y, Account;
    public Service Service;
}

enum Damage { None, Missing, BadNumber, BadService, BadZone }

ref struct Reader(string whole) {
    private readonly string whole = whole;
    private readonly ReadOnlySpan<char> text = whole;
    public int At = 0;

    private Damage Field(out Range field) {
        int start = At, n = text[start..].IndexOfAny(';', '\n');
        field = start..(start + n);
        At = start + n;
        if (n == 0) return Damage.Missing;
        if (text[At] == ';') At++;
        return Damage.None;
    }

    private Damage Number(char end, out int n) {
        int i = At;
        n = 0;
        while (char.IsAsciiDigit(text[i])) n = n * 10 + (text[i++] - '0');
        if (i == At) return text[i] == '\n' ? Damage.Missing : Damage.BadNumber;
        At = i;
        if (text[i] != end) return Damage.BadNumber;
        At = i + 1;
        return Damage.None;
    }

    // The last field: the rest of the line, or a quoted text.
    private string Note() {
        var rest = text[At..];
        if (rest[0] != '"') {
            int n = rest.IndexOf('\n');
            At += n;
            return whole.Substring(At - n, n);
        }
        Span<char> to = stackalloc char[128];
        int count = 0, i = 1;
        for (;; i++) {
            if (rest[i] == '"' && rest[++i] != '"') break;
            to[count++] = rest[i];
        }
        At += i;
        return new string(to[..count]);
    }

    public Damage Order(out Order o) {
        o = default;
        Damage d;
        if ((d = Number(';', out o.Id)) != 0) return d;
        if ((d = Field(out var customer)) != 0) return d;
        if ((d = Number(';', out o.Zone)) != 0) return d;
        if (o.Zone >= Program.Zones) return Damage.BadZone;
        if ((d = Number('.', out int kilos)) != 0) return d;
        if ((d = Number(';', out int rest)) != 0) return d;
        o.Grams = kilos * 1000 + rest;
        if ((d = Field(out var service)) != 0) return d;
        switch (text[service]) {
            case "standard": o.Service = Service.Standard; break;
            case "express": o.Service = Service.Express; break;
            case "night": o.Service = Service.Night; break;
            case "bulk": o.Service = Service.Bulk; break;
            default: return Damage.BadService;
        }
        if ((d = Number(';', out o.X)) != 0) return d;
        if ((d = Number(';', out o.Y)) != 0) return d;
        o.Customer = whole[customer];
        o.Note = Note();
        return Damage.None;
    }

    public void NextLine() => At += text[At..].IndexOf('\n') + 1;
}

sealed class Account(string name, int index) {
    public readonly string Name = name;
    public readonly int Index = index;
    public int Orders;
    public long Grams;
    public ulong Zones;
}

readonly record struct Lane(int Zone, Service Service);

// ---------------------------------------------------------------- price

// What a rule makes of a price in cents.
interface IRule {
    long Apply(in Order o, long cents);
}

sealed class Base(long[] prices) : IRule {
    public long Apply(in Order o, long cents) => cents + prices[(int)o.Service];
}

sealed class Weight(long free, long perKilo) : IRule {
    public long Apply(in Order o, long cents) => o.Grams > free ? cents + (o.Grams - free) * perKilo / 1000 : cents;
}

sealed class Distance(long x, long y, long per100) : IRule {
    public long Apply(in Order o, long cents) => cents + (Math.Abs(o.X - x) + Math.Abs(o.Y - y)) * per100 / 100;
}

sealed class Surcharge(long[] zones) : IRule {
    public long Apply(in Order o, long cents) => cents + zones[o.Zone];
}

sealed class Loyalty(Account[] accounts, long from, long percent) : IRule {
    public long Apply(in Order o, long cents) => accounts[o.Account].Orders >= from ? cents - cents * percent / 100 : cents;
}

delegate long Promotion(in Order o, long cents);

// ---------------------------------------------------------------- sort

readonly record struct Ranked(int Zone, long Cents, int Id, int At);

readonly record struct Load(int Grams, int Id);

interface IBefore<T> {
    static abstract bool Before(T a, T b);
}

readonly struct ByGrams : IBefore<Load>, IBefore<Account> {
    public static bool Before(Load a, Load b) => a.Grams < b.Grams || a.Grams == b.Grams && a.Id < b.Id;
    public static bool Before(Account a, Account b) => a.Grams < b.Grams || a.Grams == b.Grams && a.Index < b.Index;
}

// A binary heap of up to `k` elements, whose first is the one `Before` puts
// first: offered every element, it keeps the `k` largest.
sealed class Heap<T, TBefore>(int k) where TBefore : IBefore<T> {
    private readonly T[] items = new T[k];
    public int Count { get; private set; }

    private void Push(T item) {
        int i = Count++;
        while (i > 0 && TBefore.Before(item, items[(i - 1) / 2])) {
            items[i] = items[(i - 1) / 2];
            i = (i - 1) / 2;
        }
        items[i] = item;
    }

    public T Pop() {
        int n = --Count, i = 0;
        T first = items[0], last = items[n];
        for (int child; (child = 2 * i + 1) < n; i = child) {
            if (child + 1 < n && TBefore.Before(items[child + 1], items[child])) child++;
            if (!TBefore.Before(items[child], last)) break;
            items[i] = items[child];
        }
        items[i] = last;
        return first;
    }

    public void Offer(T item) {
        if (Count < items.Length) {
            Push(item);
        } else if (TBefore.Before(items[0], item)) {
            Pop();
            Push(item);
        }
    }
}

readonly struct RankedOrder : IComparer<Ranked> {
    public int Compare(Ranked a, Ranked b) =>
        a.Zone != b.Zone ? a.Zone.CompareTo(b.Zone) : a.Cents != b.Cents ? b.Cents.CompareTo(a.Cents) : a.Id.CompareTo(b.Id);
}

readonly struct NameOrder : IComparer<Account> {
    public int Compare(Account? a, Account? b) => string.CompareOrdinal(a!.Name, b!.Name);
}

// ---------------------------------------------------------------- index

sealed class Node(long key, int at) {
    public long Key = key;
    public int At = at;
    public Node? Left, Right;
}

sealed class Tree {
    public Node? Root;

    // Adds a node and gives its depth.
    public int Insert(long key, int at) {
        int depth = 1;
        ref Node? link = ref Root;
        for (; link != null; depth++) link = ref key < link.Key ? ref link.Left : ref link.Right;
        link = new Node(key, at);
        return depth;
    }

    public Node? Find(long key) {
        var n = Root;
        while (n != null && n.Key != key) n = key < n.Key ? n.Left : n.Right;
        return n;
    }

    public bool Remove(long key) {
        ref Node? link = ref Root;
        while (link != null && link.Key != key) link = ref key < link.Key ? ref link.Left : ref link.Right;
        var n = link;
        if (n == null) return false;
        if (n.Left != null && n.Right != null) {
            // The smallest of the right side takes this node's place.
            link = ref n.Right;
            while (link!.Left != null) link = ref link.Left;
            var least = link;
            n.Key = least.Key;
            n.At = least.At;
            link = least.Right;
        } else {
            link = n.Left ?? n.Right;
        }
        return true;
    }

    public static long Walk(Node? n, long check) =>
        n == null ? check : Walk(n.Right, Program.Mix(Walk(n.Left, check), n.At));
}

// ---------------------------------------------------------------- track

readonly record struct Stop(int X, int Y, int Id);

readonly record struct Tour(long Millis, long Check);

enum State { Booked, Loaded, Moving, Held, Delivered }

readonly record struct Arrival(int Minutes, bool Delivered);

sealed class Depot {
    private readonly Lock gate = new();
    public long Parcels, Minutes;

    public void Pass(int late) {
        lock (gate) {
            Parcels++;
            Minutes += late;
        }
    }
}

// ---------------------------------------------------------------- report

abstract record Json;
sealed record Flag(bool On) : Json;
sealed record Number(long N) : Json;
sealed record Text(string S) : Json;
sealed record Array_(List<Json> Items) : Json;
sealed record Object_(List<Field> Fields) : Json;
readonly record struct Field(string Key, Json Item);

sealed class JsonReader(string text) {
    private int at;

    private char Peek() => at < text.Length ? text[at] : '\0';

    private FormatException Bad() => new($"not JSON at byte {at}");

    private void Expect(char c) {
        if (Peek() != c) throw Bad();
        at++;
    }

    private string String() {
        Expect('"');
        StringBuilder? to = null;
        while (true) {
            int n = text.AsSpan(at).IndexOfAny('"', '\\');
            if (n < 0) throw Bad();
            int start = at;
            at += n + 1;
            if (text[at - 1] == '"') return to == null ? text.Substring(start, n) : to.Append(text, start, n).ToString();
            to = (to ?? new StringBuilder(32)).Append(text, start, n).Append(text[at++]);
        }
    }

    private Json Word(string w, bool on) {
        if (!text.AsSpan(at).StartsWith(w)) throw Bad();
        at += w.Length;
        return new Flag(on);
    }

    public Json Value() {
        switch (Peek()) {
            case '{':
                at++;
                var fields = new List<Field>();
                while (true) {
                    string key = String();
                    Expect(':');
                    fields.Add(new Field(key, Value()));
                    if (Peek() != ',') break;
                    at++;
                }
                Expect('}');
                return new Object_(fields);
            case '[':
                at++;
                var items = new List<Json>();
                if (Peek() != ']') {
                    items.Add(Value());
                    while (Peek() == ',') {
                        at++;
                        items.Add(Value());
                    }
                }
                Expect(']');
                return new Array_(items);
            case '"': return new Text(String());
            case 't': return Word("true", true);
            case 'f': return Word("false", false);
        }
        int from = at;
        long number = 0;
        for (char c; char.IsAsciiDigit(c = Peek()); at++) number = number * 10 + (c - '0');
        return at > from ? new Number(number) : throw Bad();
    }
}

sealed class Totals {
    public long Values, Numbers, Texts, Flags;

    public void Count(Json v) {
        Values++;
        switch (v) {
            case Flag f: Flags += f.On ? 1 : 0; break;
            case Number n: Numbers += n.N; break;
            case Text t: Texts += t.S.Length; break;
            case Array_ a: foreach (var item in a.Items) Count(item); break;
            case Object_ o: foreach (var f in o.Fields) Count(f.Item); break;
        }
    }
}

static class Program {
    public const int Zones = 64;
    const int Tariffs = 8, TourSize = 100, Threads = 4, Depots = 16, Listed = 1000;
    const long Mod = 1000000007;
    const string Report = "parcels.json";

    static readonly string[] Words = [
        "amber", "birch", "cedar", "delta", "ember", "fjord", "grove", "haven",
        "inlet", "jetty", "knoll", "larch", "maple", "north", "ocean", "prism",
        "quartz", "ridge", "stone", "thorn", "umber", "vista", "water", "xenon",
        "yield", "zephyr", "bridge", "castle", "garden", "harbor", "island", "meadow",
    ];
    static readonly string[] Services = ["standard", "express", "night", "bulk"];

    public static long Mix(long check, long n) => (long)((ulong)(check * 31 + n) % (ulong)Mod);

    static string WriteOrders(int size) {
        int customers = size / 256 + 1;
        var o = new StringBuilder(size * 72 + 64);
        var dice = new Dice(1);
        for (int id = 0; id < size; id++) {
            string family = Words[dice.Next(32)];
            int number = dice.Next(customers), zone = dice.Next(Zones), grams = 100 + dice.Next(29900);
            string service = Services[dice.Next(4)];
            int x = dice.Next(10000), y = dice.Next(10000);
            string first = Words[dice.Next(32)], second = Words[dice.Next(32)];
            int box = dice.Next(1000);
            bool quoted = dice.Next(8) == 0;
            int damage = dice.Next(40);
            o.Append(id).Append(';').Append(family).Append('-').Append(number).Append(';');
            o.Append(damage == 3 ? zone + Zones : zone).Append(';').Append(grams / 1000).Append(damage == 1 ? 'x' : '.');
            o.Append((char)('0' + grams / 100 % 10)).Append((char)('0' + grams / 10 % 10)).Append((char)('0' + grams % 10));
            o.Append(';').Append(damage == 2 ? "rocket" : service);
            if (damage != 0) {
                o.Append(';').Append(x).Append(';').Append(y).Append(';');
                if (quoted) o.Append('"').Append(first).Append(" \"\"").Append(second).Append("\"\"; box").Append(box).Append('"');
                else o.Append(first).Append(' ').Append(second).Append(" box").Append(box);
            }
            o.Append('\n');
        }
        return o.ToString();
    }

    static Order[] ParseOrders(string text, int size) {
        var orders = new Order[size];
        int n = 0;
        Span<int> bad = stackalloc int[5];
        long grams = 0, noted = 0;
        var r = new Reader(text);
        while (r.At < text.Length) {
            var d = r.Order(out orders[n]);
            if (d == Damage.None) {
                grams += orders[n].Grams;
                noted += orders[n].Note.Length;
                n++;
            } else {
                bad[(int)d]++;
            }
            r.NextLine();
        }
        Console.WriteLine($"parse {n} {bad[1]} {bad[2]} {bad[3]} {bad[4]} {grams} {noted}");
        return orders[..n];
    }

    // Sums the amount of every element under its key.
    static Dictionary<TKey, long> Tally<T, TKey>(T[] items, Func<T, TKey> key, Func<T, long> amount) where TKey : notnull {
        var sums = new Dictionary<TKey, long>();
        foreach (ref readonly var item in items.AsSpan()) CollectionsMarshal.GetValueRefOrAddDefault(sums, key(item), out _) += amount(item);
        return sums;
    }

    static Account[] GroupOrders(Order[] orders) {
        var accounts = new List<Account>();
        var byName = new Dictionary<string, Account>();
        foreach (ref var o in orders.AsSpan()) {
            ref var a = ref CollectionsMarshal.GetValueRefOrAddDefault(byName, o.Customer, out _);
            if (a == null) accounts.Add(a = new Account(o.Customer, accounts.Count));
            a.Orders++;
            a.Grams += o.Grams;
            a.Zones |= 1UL << o.Zone;
            o.Account = a.Index;
        }
        int visited = 0;
        foreach (var a in accounts) visited += BitOperations.PopCount(a.Zones);

        var zones = Tally(orders, o => o.Zone, o => o.Grams);
        int top = 0;
        for (int z = 0; z < Zones; z++) if (zones.GetValueOrDefault(z) > zones.GetValueOrDefault(top)) top = z;
        var lanes = Tally(orders, o => new Lane(o.Zone, o.Service), _ => 1);
        long busiest = 0;
        foreach (long n in lanes.Values) busiest = Math.Max(busiest, n);

        // The words are looked up by their place in the note: a string is
        // made only for a new one.
        var words = new Dictionary<string, int>();
        var bySpan = words.GetAlternateLookup<ReadOnlySpan<char>>();
        var cells = new HashSet<int>();
        foreach (ref readonly var o in orders.AsSpan()) {
            ReadOnlySpan<char> note = o.Note;
            foreach (var w in note.Split(' ')) CollectionsMarshal.GetValueRefOrAddDefault(bySpan, note[w], out _)++;
            cells.Add(o.X / 50 * 200 + o.Y / 50);
        }
        string word = "";
        int uses = 0;
        foreach (var (w, n) in words) {
            if (n > uses || n == uses && string.CompareOrdinal(w, word) < 0) (word, uses) = (w, n);
        }
        Console.WriteLine($"group {accounts.Count} {visited} {top} {zones.GetValueOrDefault(top)} {lanes.Count} {busiest} {words.Count} {word} {uses} {cells.Count}");
        return [.. accounts];
    }

    static Promotion EveryNth(int n, int percent) => (in Order o, long cents) => o.Id % n == 0 ? cents - cents * percent / 100 : cents;

    static Promotion Heavy(int from, int percent) => (in Order o, long cents) => o.Grams > from ? cents - cents * percent / 100 : cents;

    static Promotion RoundUp(int step) => (in Order _, long cents) => (cents + step - 1) / step * step;

    // One promotion that does what `first` does, then `second`.
    static Promotion Chain(Promotion first, Promotion second) => (in Order o, long cents) => second(o, first(o, cents));

    static long PriceAll(Order[] orders, IRule[] rules, Promotion promotion, long[] best) {
        long sum = 0;
        for (int i = 0; i < orders.Length; i++) {
            ref readonly var o = ref orders[i];
            long cents = 0;
            foreach (var rule in rules) cents = rule.Apply(o, cents);
            cents = promotion(o, cents);
            sum += cents;
            best[i] = Math.Min(best[i], cents);
        }
        return sum;
    }

    static long[] PriceOrders(Order[] orders, Account[] accounts) {
        var best = new long[orders.Length];
        Array.Fill(best, 1L << 40);
        long check = 0, total = 0;
        for (int t = 0; t < Tariffs; t++) {
            var surcharges = new long[Zones];
            for (int z = 0; z < Zones; z++) surcharges[z] = (z * 37 + t * 11) % 90;
            var rules = new List<IRule> {
                new Base([400 + 10 * t, 900 - 20 * t, 1200 - 30 * t, 300 + 15 * t]),
                new Weight(1000 + 500 * t, 80 + 5 * t),
                new Distance(1400 * t, 10000 - 1400 * t, 12 + t),
                new Surcharge(surcharges),
            };
            if (t % 2 == 1) rules.Add(new Loyalty(accounts, 4 + t, 3 + t));
            var promotion = Chain(Chain(EveryNth(7 + t, 10), Heavy(20000 - 500 * t, 5)), RoundUp(5));
            check = Mix(check, PriceAll(orders, [.. rules], promotion, best));
        }
        foreach (long b in best) total += b;
        Console.WriteLine($"price {total} {check}");
        return best;
    }

    static Ranked[] SortOrders(Order[] orders, long[] prices, Account[] accounts) {
        var ranked = new Ranked[orders.Length];
        for (int i = 0; i < ranked.Length; i++) ranked[i] = new Ranked(orders[i].Zone, prices[i], orders[i].Id, i);
        ranked.AsSpan().Sort(new RankedOrder());
        long check = 0, names = 0, heaviest = 0, loyal = 0;
        foreach (var r in ranked) check = Mix(check, r.Id);
        var byName = (Account[])accounts.Clone();
        byName.AsSpan().Sort(new NameOrder());
        foreach (var a in byName) names = Mix(names, a.Index);
        var loads = new Heap<Load, ByGrams>(1000);
        foreach (ref readonly var o in orders.AsSpan()) loads.Offer(new Load(o.Grams, o.Id));
        while (loads.Count > 0) heaviest = Mix(heaviest, loads.Pop().Id);
        var best = new Heap<Account, ByGrams>(1000);
        foreach (var a in accounts) best.Offer(a);
        while (best.Count > 0) loyal = Mix(loyal, best.Pop().Index);
        Console.WriteLine($"sort {check} {names} {heaviest} {loyal}");
        return ranked;
    }

    static long KeyOf(long id) => id * 2654435761 % 4294967296;

    static void IndexOrders(Order[] orders, int size) {
        var tree = new Tree();
        int depth = 0, found = 0, removed = 0;
        long sum = 0;
        for (int i = 0; i < orders.Length; i++) depth = Math.Max(depth, tree.Insert(KeyOf(orders[i].Id), i));
        for (int q = 0; q < 2 * size; q++) {
            if (tree.Find(KeyOf(q)) is { } n) {
                found++;
                sum += n.At;
            }
        }
        for (int q = 0; q < size; q += 2) if (tree.Remove(KeyOf(q))) removed++;
        Console.WriteLine($"index {depth} {found} {sum} {removed} {Tree.Walk(tree.Root, 0)}");
    }

    static readonly Stop Hub = new(5000, 5000, 0);

    static double Between(in Stop a, in Stop b) {
        int dx = a.X - b.X, dy = a.Y - b.Y;
        return Math.Sqrt(dx * dx + dy * dy);
    }

    // The stops from the hub and back: each time the nearest one next, then
    // pairs of legs crossed over while that makes the tour shorter.
    static Tour Plan(Span<Stop> stops) {
        int n = stops.Length;
        var from = Hub;
        for (int i = 0; i < n; i++) {
            int best = i, least = int.MaxValue;
            for (int j = i; j < stops.Length; j++) {
                int dx = stops[j].X - from.X, dy = stops[j].Y - from.Y, d = dx * dx + dy * dy;
                if (d < least) (least, best) = (d, j);
            }
            from = stops[best];
            stops[best] = stops[i];
            stops[i] = from;
        }
        bool better = true;
        for (int pass = 0; better && pass < 4; pass++) {
            better = false;
            for (int i = 0; i < n - 1; i++) {
                Stop a = i == 0 ? Hub : stops[i - 1], b = stops[i];
                double ab = Between(a, b);
                for (int j = i + 1; j < stops.Length; j++) {
                    Stop c = stops[j], d = j + 1 == stops.Length ? Hub : stops[j + 1];
                    if (Between(a, c) + Between(b, d) < ab + Between(c, d) - 0.0000001) {
                        stops[i..(j + 1)].Reverse();
                        b = c;
                        ab = Between(a, b);
                        better = true;
                    }
                }
            }
        }
        double length = 0;
        long check = 0;
        from = Hub;
        foreach (var s in stops) {
            length += Between(from, s);
            check = Mix(check, s.Id);
            from = s;
        }
        length += Between(from, Hub);
        return new Tour((long)Math.Floor(length * 1000), check);
    }

    static void RouteOrders(Order[] orders, Ranked[] ranked) {
        var stops = new Stop[ranked.Length];
        var tours = new List<Range>();
        int start = 0;
        for (int i = 0; i < ranked.Length; i++) {
            if (i > start && (ranked[i].Zone != ranked[start].Zone || i - start == TourSize)) {
                tours.Add(start..i);
                start = i;
            }
            ref readonly var o = ref orders[ranked[i].At];
            stops[i] = new Stop(o.X, o.Y, o.Id);
        }
        if (start < stops.Length) tours.Add(start..stops.Length);
        var plans = new Tour[tours.Count];
        int next = -1;
        var workers = new Thread[Threads];
        for (int w = 0; w < Threads; w++) {
            workers[w] = new Thread(() => {
                for (int i; (i = Interlocked.Increment(ref next)) < plans.Length;) plans[i] = Plan(stops.AsSpan(tours[i]));
            });
            workers[w].Start();
        }
        foreach (var w in workers) w.Join();
        long millis = 0, check = 0;
        foreach (var p in plans) {
            millis += p.Millis;
            check = Mix(check, p.Check);
        }
        Console.WriteLine($"route {plans.Length} {millis} {check}");
    }

    // What happens to a parcel in at most 24 scans.
    static Arrival Journey(int id) {
        var dice = new Dice(id + 1);
        var state = State.Booked;
        int minutes = 0;
        for (int k = 0; k < 24 && state != State.Delivered; k++) {
            int roll = dice.Next(240), e = roll % 4;
            minutes += roll / 4;
            if (state == State.Held) minutes += 30;
            state = state switch {
                State.Booked => e == 0 ? State.Booked : State.Loaded,
                State.Loaded => e == 1 ? State.Held : State.Moving,
                State.Moving => e == 3 ? State.Held : e == 2 ? State.Delivered : State.Moving,
                State.Held => State.Moving,
                _ => state,
            };
        }
        return new Arrival(minutes, state == State.Delivered);
    }

    static async Task TrackOrders(Order[] orders) {
        var depots = new Depot[Depots];
        for (int i = 0; i < Depots; i++) depots[i] = new Depot();
        var arrivals = Channel.CreateBounded<Arrival>(new BoundedChannelOptions(1024) { SingleReader = true });
        var start = Task.Run(() => {
            foreach (var o in orders) {
                int id = o.Id;
                var depot = depots[o.Zone % Depots];
                _ = Task.Run(async () => {
                    var a = Journey(id);
                    depot.Pass(a.Minutes);
                    await arrivals.Writer.WriteAsync(a);
                });
            }
        });
        long minutes = 0, spread = 0, check = 0;
        int longest = 0, delivered = 0;
        var hours = new int[64];
        for (int i = 0; i < orders.Length; i++) {
            var a = await arrivals.Reader.ReadAsync();
            minutes += a.Minutes;
            longest = Math.Max(longest, a.Minutes);
            if (a.Delivered) delivered++;
            hours[a.Minutes / 60]++;
        }
        await start;
        foreach (int n in hours) spread = Mix(spread, n);
        foreach (var d in depots) check = Mix(check, d.Parcels * 1000003 + d.Minutes);
        Console.WriteLine($"track {minutes} {longest} {delivered} {spread} {check}");
    }

    static void WriteText(string s, StringBuilder to) {
        to.Append('"');
        var rest = s.AsSpan();
        for (int n; (n = rest.IndexOfAny('"', '\\')) >= 0; rest = rest[(n + 1)..]) to.Append(rest[..n]).Append('\\').Append(rest[n]);
        to.Append(rest).Append('"');
    }

    static void WriteJson(Json v, StringBuilder to) {
        switch (v) {
            case Flag f: to.Append(f.On ? "true" : "false"); break;
            case Number n: to.Append(n.N); break;
            case Text t: WriteText(t.S, to); break;
            case Array_ a:
                to.Append('[');
                for (int i = 0; i < a.Items.Count; i++) {
                    if (i > 0) to.Append(',');
                    WriteJson(a.Items[i], to);
                }
                to.Append(']');
                break;
            case Object_ o:
                to.Append('{');
                for (int i = 0; i < o.Fields.Count; i++) {
                    if (i > 0) to.Append(',');
                    WriteText(o.Fields[i].Key, to);
                    to.Append(':');
                    WriteJson(o.Fields[i].Item, to);
                }
                to.Append('}');
                break;
        }
    }

    static void ReportOrders(Order[] orders, Ranked[] ranked) {
        var zones = new List<Json>();
        var parcels = new List<Json>();
        long cents = 0;
        for (int i = 0; i < ranked.Length; i++) {
            var r = ranked[i];
            ref readonly var o = ref orders[r.At];
            cents += r.Cents;
            if (parcels.Count < Listed) {
                parcels.Add(new Object_([
                    new("id", new Number(o.Id)),
                    new("customer", new Text(o.Customer)),
                    new("cents", new Number(r.Cents)),
                    new("heavy", new Flag(o.Grams > 20000)),
                    new("note", new Text(o.Note)),
                ]));
            }
            if (i + 1 == ranked.Length || ranked[i + 1].Zone != r.Zone) {
                zones.Add(new Object_([new("zone", new Number(r.Zone)), new("cents", new Number(cents)), new("parcels", new Array_(parcels))]));
                parcels = [];
                cents = 0;
            }
        }
        var to = new StringBuilder();
        WriteJson(new Array_(zones), to);
        File.WriteAllText(Report, to.ToString());
        string text = File.ReadAllText(Report);
        File.Delete(Report);
        var t = new Totals();
        t.Count(new JsonReader(text).Value());
        Console.WriteLine($"report {text.Length} {t.Values} {t.Numbers} {t.Texts} {t.Flags}");
    }

    static long last;

    static void Lap(string step) {
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        Console.Error.WriteLine($"{step} {(now - last) * 1000000 / System.Diagnostics.Stopwatch.Frequency}");
        last = now;
    }

    static async Task Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        last = System.Diagnostics.Stopwatch.GetTimestamp();
        string text = WriteOrders(size);
        Console.WriteLine($"write {text.Length}");
        Lap("write");
        var orders = ParseOrders(text, size);
        Lap("parse");
        var accounts = GroupOrders(orders);
        Lap("group");
        var prices = PriceOrders(orders, accounts);
        Lap("price");
        var ranked = SortOrders(orders, prices, accounts);
        Lap("sort");
        IndexOrders(orders, size);
        Lap("index");
        RouteOrders(orders, ranked);
        Lap("route");
        await TrackOrders(orders);
        Lap("track");
        ReportOrders(orders, ranked);
        Lap("report");
    }
}
