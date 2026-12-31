# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""parcels in Python: the nine steps of main.dovy. The tours are planned by
processes, since one lock lets one thread of Python run at a time; the light
tasks are coroutines of asyncio, on one thread, so the depots need no lock.
The tree of the report is made of Python's own dicts and lists."""

import asyncio
import os
import sys
from collections import Counter, defaultdict
from math import floor, sqrt
from multiprocessing import get_context
from time import perf_counter_ns

ZONES, TARIFFS, TOUR, THREADS, DEPOTS, LISTED = 64, 8, 100, 4, 16, 1000
MOD = 1000000007
REPORT = "parcels.json"

WORDS = [
    "amber", "birch", "cedar", "delta", "ember", "fjord", "grove", "haven",
    "inlet", "jetty", "knoll", "larch", "maple", "north", "ocean", "prism",
    "quartz", "ridge", "stone", "thorn", "umber", "vista", "water", "xenon",
    "yield", "zephyr", "bridge", "castle", "garden", "harbor", "island", "meadow",
]
SERVICES = ["standard", "express", "night", "bulk"]


class Dice:
    """Numbers from a Lehmer generator, the same in every language."""

    __slots__ = ("state",)

    def __init__(self, state):
        self.state = state

    def next(self, n):
        self.state = state = self.state * 48271 % 2147483647
        return state % n


def checked(numbers, check=0):
    for n in numbers:
        check = (check * 31 + n) % MOD
    return check


# ---------------------------------------------------------------- write


def write_orders(size):
    customers = size // 256 + 1
    lines = []
    roll = Dice(1).next
    for id in range(size):
        family = WORDS[roll(32)]
        number = roll(customers)
        zone = roll(ZONES)
        grams = 100 + roll(29900)
        service = SERVICES[roll(4)]
        x = roll(10000)
        y = roll(10000)
        first = WORDS[roll(32)]
        second = WORDS[roll(32)]
        box = roll(1000)
        quoted = roll(8) == 0
        damage = roll(40)
        point = "."
        if damage < 4:
            if damage == 0:
                lines.append(f"{id};{family}-{number};{zone};{grams // 1000}.{grams % 1000:03};{service}\n")
                continue
            if damage == 1:
                point = "x"
            elif damage == 2:
                service = "rocket"
            else:
                zone += ZONES
        note = f'"{first} ""{second}""; box{box}"' if quoted else f"{first} {second} box{box}"
        lines.append(f"{id};{family}-{number};{zone};{grams // 1000}{point}{grams % 1000:03};{service};{x};{y};{note}\n")
    return "".join(lines)


# ---------------------------------------------------------------- parse


class Order:
    __slots__ = ("id", "customer", "zone", "grams", "service", "x", "y", "note", "account")

    def __init__(self, id, customer, zone, grams, service, x, y, note):
        self.id = id
        self.customer = customer
        self.zone = zone
        self.grams = grams
        self.service = service
        self.x = x
        self.y = y
        self.note = note


class Missing(Exception):
    pass


class BadNumber(Exception):
    pass


class BadService(Exception):
    pass


class BadZone(Exception):
    pass


SERVICE_NUMBERS = {name: i for i, name in enumerate(SERVICES)}


def number(text):
    if text.isdecimal():
        return int(text)
    raise BadNumber if text else Missing


def parse_order(line):
    fields = line.split(";", 7)
    if len(fields) < 5:
        raise Missing
    id = number(fields[0])
    customer = fields[1]
    if not customer:
        raise Missing
    zone = number(fields[2])
    if zone >= ZONES:
        raise BadZone
    kilos, point, rest = fields[3].partition(".")
    if not point:
        raise BadNumber
    grams = number(kilos) * 1000 + number(rest)
    service = SERVICE_NUMBERS.get(fields[4])
    if service is None:
        raise BadService
    if len(fields) < 8:
        raise Missing
    note = fields[7]
    if note.startswith('"'):
        note = note[1:-1].replace('""', '"')
    return Order(id, customer, zone, grams, service, number(fields[5]), number(fields[6]), note)


def parse_orders(text):
    orders = []
    missing = numbers = services = zones = grams = noted = 0
    for line in text.splitlines():
        try:
            o = parse_order(line)
        except Missing:
            missing += 1
        except BadNumber:
            numbers += 1
        except BadService:
            services += 1
        except BadZone:
            zones += 1
        else:
            grams += o.grams
            noted += len(o.note)
            orders.append(o)
    print("parse", len(orders), missing, numbers, services, zones, grams, noted)
    return orders


# ---------------------------------------------------------------- group


class Account:
    __slots__ = ("name", "index", "orders", "grams", "zones")

    def __init__(self, name, index):
        self.name = name
        self.index = index
        self.orders = 0
        self.grams = 0
        self.zones = 0


def tally(items, key, amount):
    """Sums the amount of every element under its key."""
    sums = defaultdict(int)
    for item in items:
        sums[key(item)] += amount(item)
    return sums


def group_orders(orders):
    accounts = []
    by_name = {}
    for o in orders:
        a = by_name.get(o.customer)
        if a is None:
            a = by_name[o.customer] = Account(o.customer, len(accounts))
            accounts.append(a)
        a.orders += 1
        a.grams += o.grams
        a.zones |= 1 << o.zone
        o.account = a.index
    visited = sum(a.zones.bit_count() for a in accounts)
    zones = tally(orders, lambda o: o.zone, lambda o: o.grams)
    top = max(range(ZONES), key=lambda z: zones[z])
    lanes = tally(orders, lambda o: (o.zone, o.service), lambda o: 1)
    words = Counter()
    for o in orders:
        words.update(o.note.split(" "))
    cells = {o.x // 50 * 200 + o.y // 50 for o in orders}
    word, uses = min(words.items(), key=lambda w: (-w[1], w[0]))
    print("group", len(accounts), visited, top, zones[top], len(lanes), max(lanes.values()), len(words), word, uses, len(cells))
    return accounts


# ---------------------------------------------------------------- price


class Base:
    """What a rule makes of a price in cents."""

    __slots__ = ("prices",)

    def __init__(self, prices):
        self.prices = prices

    def apply(self, o, cents):
        return cents + self.prices[o.service]


class Weight:
    __slots__ = ("free", "per_kilo")

    def __init__(self, free, per_kilo):
        self.free = free
        self.per_kilo = per_kilo

    def apply(self, o, cents):
        extra = o.grams - self.free
        return cents + extra * self.per_kilo // 1000 if extra > 0 else cents


class Distance:
    __slots__ = ("x", "y", "per100")

    def __init__(self, x, y, per100):
        self.x = x
        self.y = y
        self.per100 = per100

    def apply(self, o, cents):
        return cents + (abs(o.x - self.x) + abs(o.y - self.y)) * self.per100 // 100


class Surcharge:
    __slots__ = ("zones",)

    def __init__(self, zones):
        self.zones = zones

    def apply(self, o, cents):
        return cents + self.zones[o.zone]


class Loyalty:
    __slots__ = ("accounts", "start", "percent")

    def __init__(self, accounts, start, percent):
        self.accounts = accounts
        self.start = start
        self.percent = percent

    def apply(self, o, cents):
        return cents - cents * self.percent // 100 if self.accounts[o.account].orders >= self.start else cents


def every_nth(n, percent):
    return lambda o, cents: cents - cents * percent // 100 if o.id % n == 0 else cents


def heavy(start, percent):
    return lambda o, cents: cents - cents * percent // 100 if o.grams > start else cents


def round_up(step):
    return lambda o, cents: (cents + step - 1) // step * step


def chain(first, second):
    """One promotion that does what `first` does, then `second`."""
    return lambda o, cents: second(o, first(o, cents))


def price_all(orders, rules, promotion, best):
    total = 0
    applies = [rule.apply for rule in rules]
    for i, o in enumerate(orders):
        cents = 0
        for apply in applies:
            cents = apply(o, cents)
        cents = promotion(o, cents)
        total += cents
        if cents < best[i]:
            best[i] = cents
    return total


def price_orders(orders, accounts):
    best = [1 << 40] * len(orders)
    sums = []
    for t in range(TARIFFS):
        rules = [
            Base([400 + 10 * t, 900 - 20 * t, 1200 - 30 * t, 300 + 15 * t]),
            Weight(1000 + 500 * t, 80 + 5 * t),
            Distance(1400 * t, 10000 - 1400 * t, 12 + t),
            Surcharge([(z * 37 + t * 11) % 90 for z in range(ZONES)]),
        ]
        if t % 2 == 1:
            rules.append(Loyalty(accounts, 4 + t, 3 + t))
        promotion = chain(chain(every_nth(7 + t, 10), heavy(20000 - 500 * t, 5)), round_up(5))
        sums.append(price_all(orders, rules, promotion, best))
    print("price", sum(best), checked(sums))
    return best


# ---------------------------------------------------------------- sort


class Heap:
    """A binary heap whose first element is the smallest by `<`."""

    __slots__ = ("items",)

    def __init__(self):
        self.items = []

    def push(self, item):
        items = self.items
        i = len(items)
        items.append(item)
        while i > 0:
            up = (i - 1) >> 1
            if not item < items[up]:
                break
            items[i] = items[up]
            i = up
        items[i] = item

    def pop(self):
        items = self.items
        last = items.pop()
        n = len(items)
        if n == 0:
            return last
        first = items[0]
        i = 0
        while (child := 2 * i + 1) < n:
            if child + 1 < n and items[child + 1] < items[child]:
                child += 1
            if not items[child] < last:
                break
            items[i] = items[child]
            i = child
        items[i] = last
        return first


def largest(items, k):
    """The k largest elements, the smallest of them first."""
    heap = Heap()
    held = heap.items
    for item in items:
        if len(held) < k:
            heap.push(item)
        elif held[0] < item:
            heap.pop()
            heap.push(item)
    while held:
        yield heap.pop()


def sort_orders(orders, prices, accounts):
    # The tuples compare in the order wanted: the price is negative so that
    # the dearest comes first.
    ranked = sorted((o.zone, -cents, o.id, i) for i, (o, cents) in enumerate(zip(orders, prices)))
    check = checked(id for _, _, id, _ in ranked)
    names = checked(a.index for a in sorted(accounts, key=lambda a: a.name))
    heaviest = checked(id for _, id in largest(((o.grams, o.id) for o in orders), 1000))
    loyal = checked(i for _, i in largest(((a.grams, a.index) for a in accounts), 1000))
    print("sort", check, names, heaviest, loyal)
    return ranked


# ---------------------------------------------------------------- index


class Node:
    __slots__ = ("key", "at", "left", "right")

    def __init__(self, key, at):
        self.key = key
        self.at = at
        self.left = None
        self.right = None


class Tree:
    __slots__ = ("root",)

    def __init__(self):
        self.root = None

    def insert(self, key, at):
        """Adds a node and gives its depth."""
        n = self.root
        if n is None:
            self.root = Node(key, at)
            return 1
        depth = 2
        while True:
            if key < n.key:
                if n.left is None:
                    n.left = Node(key, at)
                    return depth
                n = n.left
            else:
                if n.right is None:
                    n.right = Node(key, at)
                    return depth
                n = n.right
            depth += 1

    def find(self, key):
        n = self.root
        while n is not None and (k := n.key) != key:
            n = n.left if key < k else n.right
        return n

    def remove(self, key):
        parent, n = None, self.root
        while n is not None and (k := n.key) != key:
            parent = n
            n = n.left if key < k else n.right
        if n is None:
            return False
        if n.left is not None and n.right is not None:
            # The smallest of the right side takes this node's place.
            above, least = n, n.right
            while least.left is not None:
                above = least
                least = least.left
            n.key = least.key
            n.at = least.at
            if above is n:
                above.right = least.right
            else:
                above.left = least.right
            return True
        child = n.right if n.left is None else n.left
        if parent is None:
            self.root = child
        elif parent.left is n:
            parent.left = child
        else:
            parent.right = child
        return True


def walk(n, check):
    if n is None:
        return check
    return walk(n.right, (walk(n.left, check) * 31 + n.at) % MOD)


def key_of(id):
    return id * 2654435761 % 4294967296


def index_orders(orders, size):
    tree = Tree()
    depth = found = total = removed = 0
    for i, o in enumerate(orders):
        depth = max(depth, tree.insert(key_of(o.id), i))
    for q in range(2 * size):
        n = tree.find(key_of(q))
        if n is not None:
            found += 1
            total += n.at
    for q in range(0, size, 2):
        if tree.remove(key_of(q)):
            removed += 1
    print("index", depth, found, total, removed, walk(tree.root, 0))


# ---------------------------------------------------------------- route

HUB = (5000, 5000, 0)


def plan(stops):
    """The stops from the hub and back: each time the nearest one next, then
    pairs of legs crossed over while that makes the tour shorter."""
    n = len(stops)
    fx, fy, _ = HUB
    for i in range(n):
        best, least = i, 1 << 40
        for j in range(i, n):
            x, y, _ = stops[j]
            dx = x - fx
            dy = y - fy
            d = dx * dx + dy * dy
            if d < least:
                least = d
                best = j
        stops[i], stops[best] = stops[best], stops[i]
        fx, fy, _ = stops[i]
    stops.append(HUB)
    better = True
    turn = 0
    while better and turn < 4:
        better = False
        turn += 1
        for i in range(n - 1):
            ax, ay, _ = HUB if i == 0 else stops[i - 1]
            bx, by, _ = stops[i]
            ab = sqrt((ax - bx) * (ax - bx) + (ay - by) * (ay - by))
            cx, cy, _ = stops[i + 1]
            for j in range(i + 1, n):
                dx, dy, _ = stops[j + 1]
                u = ax - cx
                v = ay - cy
                w = bx - dx
                z = by - dy
                p = cx - dx
                q = cy - dy
                if sqrt(u * u + v * v) + sqrt(w * w + z * z) < ab + sqrt(p * p + q * q) - 0.0000001:
                    part = stops[i : j + 1]
                    part.reverse()
                    stops[i : j + 1] = part
                    bx = cx
                    by = cy
                    ab = sqrt((ax - bx) * (ax - bx) + (ay - by) * (ay - by))
                    better = True
                cx = dx
                cy = dy
    length = 0.0
    fx, fy, _ = HUB
    for x, y, _ in stops:
        length += sqrt((fx - x) * (fx - x) + (fy - y) * (fy - y))
        fx, fy = x, y
    stops.pop()
    return floor(length * 1000), checked(id for _, _, id in stops)


def route_orders(orders, ranked):
    tours = []
    zone = None
    for r in ranked:
        if r[0] != zone or len(tours[-1]) == TOUR:
            tours.append([])
            zone = r[0]
        o = orders[r[3]]
        tours[-1].append((o.x, o.y, o.id))
    with get_context("fork").Pool(THREADS) as pool:
        plans = pool.map(plan, tours, chunksize=8)
    print("route", len(plans), sum(p[0] for p in plans), checked(p[1] for p in plans))


# ---------------------------------------------------------------- track

BOOKED, LOADED, MOVING, HELD, DELIVERED = range(5)


class Depot:
    __slots__ = ("parcels", "minutes")

    def __init__(self):
        self.parcels = 0
        self.minutes = 0


def journey(id):
    """What happens to a parcel in at most 24 scans."""
    dice = id + 1
    state, minutes = BOOKED, 0
    for _ in range(24):
        dice = dice * 48271 % 2147483647
        roll = dice % 240
        event = roll & 3
        minutes += roll >> 2
        if state == MOVING:
            if event == 3:
                state = HELD
            elif event == 2:
                return minutes, True
        elif state == BOOKED:
            if event != 0:
                state = LOADED
        elif state == LOADED:
            state = HELD if event == 1 else MOVING
        else:
            minutes += 30
            state = MOVING
    return minutes, False


async def track(id, depot, arrivals):
    a = journey(id)
    depot.parcels += 1
    depot.minutes += a[0]
    await arrivals.put(a)


async def track_orders(orders):
    depots = [Depot() for _ in range(DEPOTS)]
    arrivals = asyncio.Queue(1024)
    minutes = longest = delivered = 0
    hours = [0] * 64
    async with asyncio.TaskGroup() as group:
        for o in orders:
            group.create_task(track(o.id, depots[o.zone % DEPOTS], arrivals))
        for _ in orders:
            late, arrived = await arrivals.get()
            minutes += late
            if late > longest:
                longest = late
            if arrived:
                delivered += 1
            hours[late // 60] += 1
    print("track", minutes, longest, delivered, checked(hours), checked(d.parcels * 1000003 + d.minutes for d in depots))


# ---------------------------------------------------------------- report


def text_to_json(s):
    if '"' in s or "\\" in s:
        s = s.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{s}"'


def to_json(v):
    kind = type(v)
    if kind is str:
        return text_to_json(v)
    if kind is int:
        return str(v)
    if kind is bool:
        return "true" if v else "false"
    if kind is list:
        return "[" + ",".join([to_json(item) for item in v]) + "]"
    return "{" + ",".join([f"{text_to_json(key)}:{to_json(item)}" for key, item in v.items()]) + "}"


class JsonReader:
    __slots__ = ("text", "at")

    def __init__(self, text):
        self.text = text
        self.at = 0

    def bad(self):
        return ValueError(f"not JSON at byte {self.at}")

    def string(self):
        text = self.text
        start = self.at + 1
        if text[self.at] != '"':
            raise self.bad()
        end = text.find('"', start)
        if end < 0:
            raise self.bad()
        slash = text.find("\\", start, end)
        if slash < 0:
            self.at = end + 1
            return text[start:end]
        out = []
        while slash >= 0:
            out.append(text[start:slash])
            out.append(text[slash + 1])
            start = slash + 2
            end = text.find('"', start)
            if end < 0:
                raise self.bad()
            slash = text.find("\\", start, end)
        out.append(text[start:end])
        self.at = end + 1
        return "".join(out)

    def value(self):
        text = self.text
        at = self.at
        c = text[at]
        if c == '"':
            return self.string()
        if c == "{":
            fields = {}
            while True:
                self.at += 1
                key = self.string()
                if text[self.at] != ":":
                    raise self.bad()
                self.at += 1
                fields[key] = self.value()
                if text[self.at] != ",":
                    break
            if text[self.at] != "}":
                raise self.bad()
            self.at += 1
            return fields
        if c == "[":
            items = []
            if text[at + 1] == "]":
                self.at += 2
                return items
            while True:
                self.at += 1
                items.append(self.value())
                if text[self.at] != ",":
                    break
            if text[self.at] != "]":
                raise self.bad()
            self.at += 1
            return items
        if text.startswith("true", at):
            self.at += 4
            return True
        if text.startswith("false", at):
            self.at += 5
            return False
        end = at
        while text[end].isdecimal():
            end += 1
        if end == at:
            raise self.bad()
        self.at = end
        return int(text[at:end])


class Totals:
    __slots__ = ("values", "numbers", "texts", "flags")

    def __init__(self):
        self.values = self.numbers = self.texts = self.flags = 0

    def count(self, v):
        self.values += 1
        kind = type(v)
        if kind is str:
            self.texts += len(v)
        elif kind is int:
            self.numbers += v
        elif kind is bool:
            self.flags += v
        elif kind is list:
            for item in v:
                self.count(item)
        else:
            for item in v.values():
                self.count(item)


def report_orders(orders, ranked):
    zones = []
    zone = None
    for z, negative, _, at in ranked:
        if zone is None or zone["zone"] != z:
            zone = {"zone": z, "cents": 0, "parcels": []}
            zones.append(zone)
        zone["cents"] -= negative
        parcels = zone["parcels"]
        if len(parcels) < LISTED:
            o = orders[at]
            parcels.append({"id": o.id, "customer": o.customer, "cents": -negative, "heavy": o.grams > 20000, "note": o.note})
    with open(REPORT, "w", encoding="utf-8") as f:
        f.write(to_json(zones))
    with open(REPORT, encoding="utf-8") as f:
        text = f.read()
    os.remove(REPORT)
    t = Totals()
    t.count(JsonReader(text).value())
    print("report", len(text), t.values, t.numbers, t.texts, t.flags)


# ----------------------------------------------------------------

last = 0


def lap(step):
    global last
    now = perf_counter_ns()
    print(step, (now - last) // 1000, file=sys.stderr)
    last = now


def main():
    global last
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    last = perf_counter_ns()
    text = write_orders(size)
    print("write", len(text))
    lap("write")
    orders = parse_orders(text)
    lap("parse")
    accounts = group_orders(orders)
    lap("group")
    prices = price_orders(orders, accounts)
    lap("price")
    ranked = sort_orders(orders, prices, accounts)
    lap("sort")
    index_orders(orders, size)
    lap("index")
    # What is still in the buffer would be printed again by each process.
    sys.stdout.flush()
    route_orders(orders, ranked)
    lap("route")
    asyncio.run(track_orders(orders))
    lap("track")
    report_orders(orders, ranked)
    lap("report")


if __name__ == "__main__":
    main()
