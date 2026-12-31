<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// parcels in PHP: the nine steps of main.dovy. PHP has no threads, so the
// tours are planned by processes (the standard pcntl extension), each with
// every fourth tour; the light tasks are fibers on one thread, driven by a
// small loop, so the depots need no lock. The tree of the report is made of
// PHP's own arrays.

declare(strict_types=1);

const ZONES = 64, TARIFFS = 8, TOUR = 100, THREADS = 4, DEPOTS = 16, LISTED = 1000;
const MOD = 1000000007;
const REPORT = "parcels.json";

const WORDS = [
    "amber", "birch", "cedar", "delta", "ember", "fjord", "grove", "haven",
    "inlet", "jetty", "knoll", "larch", "maple", "north", "ocean", "prism",
    "quartz", "ridge", "stone", "thorn", "umber", "vista", "water", "xenon",
    "yield", "zephyr", "bridge", "castle", "garden", "harbor", "island", "meadow",
];
const SERVICES = ["standard", "express", "night", "bulk"];

/** Numbers from a Lehmer generator, the same in every language. */
final class Dice {
    public function __construct(private int $state) {}

    public function next(int $n): int {
        $this->state = $this->state * 48271 % 2147483647;
        return $this->state % $n;
    }
}

function mix(int $check, int $n): int {
    return ($check * 31 + $n) % MOD;
}

// ---------------------------------------------------------------- write

function writeOrders(int $size): string {
    $customers = intdiv($size, 256) + 1;
    $out = "";
    $dice = new Dice(1);
    for ($id = 0; $id < $size; $id++) {
        $family = WORDS[$dice->next(32)];
        $number = $dice->next($customers);
        $zone = $dice->next(ZONES);
        $grams = 100 + $dice->next(29900);
        $service = SERVICES[$dice->next(4)];
        $x = $dice->next(10000);
        $y = $dice->next(10000);
        $first = WORDS[$dice->next(32)];
        $second = WORDS[$dice->next(32)];
        $box = $dice->next(1000);
        $quoted = $dice->next(8) === 0;
        $damage = $dice->next(40);
        $point = ".";
        if ($damage === 1) $point = "x";
        elseif ($damage === 2) $service = "rocket";
        elseif ($damage === 3) $zone += ZONES;
        $kilos = intdiv($grams, 1000);
        $rest = $grams % 1000;
        $zeros = $rest < 10 ? "00" : ($rest < 100 ? "0" : "");
        if ($damage === 0) $out .= "$id;$family-$number;$zone;$kilos$point$zeros$rest;$service\n";
        elseif ($quoted) $out .= "$id;$family-$number;$zone;$kilos$point$zeros$rest;$service;$x;$y;\"$first \"\"$second\"\"; box$box\"\n";
        else $out .= "$id;$family-$number;$zone;$kilos$point$zeros$rest;$service;$x;$y;$first $second box$box\n";
    }
    return $out;
}

// ---------------------------------------------------------------- parse

enum Damage {
    case Missing;
    case BadNumber;
    case BadService;
    case BadZone;
}

final class Order {
    public int $account = 0;

    public function __construct(
        public readonly int $id,
        public readonly string $customer,
        public readonly int $zone,
        public readonly int $grams,
        public readonly int $service,
        public readonly int $x,
        public readonly int $y,
        public readonly string $note,
    ) {}
}

/** The number a text holds, or what is wrong with it. */
function number(string $text): int|Damage {
    if (ctype_digit($text)) return (int)$text;
    return $text === "" ? Damage::Missing : Damage::BadNumber;
}

function parseOrder(string $line): Order|Damage {
    static $services = ["standard" => 0, "express" => 1, "night" => 2, "bulk" => 3];
    $fields = explode(";", $line, 8);
    if (count($fields) < 5) return Damage::Missing;
    $id = number($fields[0]);
    if ($id instanceof Damage) return $id;
    if ($fields[1] === "") return Damage::Missing;
    $zone = number($fields[2]);
    if ($zone instanceof Damage) return $zone;
    if ($zone >= ZONES) return Damage::BadZone;
    $weight = explode(".", $fields[3], 2);
    if (count($weight) < 2) return Damage::BadNumber;
    $kilos = number($weight[0]);
    if ($kilos instanceof Damage) return $kilos;
    $rest = number($weight[1]);
    if ($rest instanceof Damage) return $rest;
    $service = $services[$fields[4]] ?? Damage::BadService;
    if ($service instanceof Damage) return $service;
    if (count($fields) < 8) return Damage::Missing;
    $x = number($fields[5]);
    if ($x instanceof Damage) return $x;
    $y = number($fields[6]);
    if ($y instanceof Damage) return $y;
    $note = $fields[7];
    if ($note !== "" && $note[0] === '"') $note = str_replace('""', '"', substr($note, 1, -1));
    return new Order($id, $fields[1], $zone, $kilos * 1000 + $rest, $service, $x, $y, $note);
}

/** @return list<Order> */
function parseOrders(string $text): array {
    $orders = [];
    $missing = $numbers = $services = $zones = $grams = $noted = 0;
    for ($at = 0, $length = strlen($text); $at < $length; $at = $end + 1) {
        $end = strpos($text, "\n", $at);
        $o = parseOrder(substr($text, $at, $end - $at));
        if ($o instanceof Order) {
            $grams += $o->grams;
            $noted += strlen($o->note);
            $orders[] = $o;
        } else {
            match ($o) {
                Damage::Missing => $missing++,
                Damage::BadNumber => $numbers++,
                Damage::BadService => $services++,
                Damage::BadZone => $zones++,
            };
        }
    }
    echo "parse ", count($orders), " $missing $numbers $services $zones $grams $noted\n";
    return $orders;
}

// ---------------------------------------------------------------- group

final class Account {
    public int $orders = 0;
    public int $grams = 0;
    /** The zones visited, one bit for each. */
    public int $zones = 0;

    public function __construct(public readonly string $name, public readonly int $index) {}
}

/** The number of bits of the lower half of a number. */
function bitCount(int $n): int {
    $n = ($n & 0x55555555) + (($n >> 1) & 0x55555555);
    $n = ($n & 0x33333333) + (($n >> 2) & 0x33333333);
    $n = ($n + ($n >> 4)) & 0x0f0f0f0f;
    return ($n * 0x01010101 >> 24) & 63;
}

/** Sums the amount of every element under its key. */
function tally(array $items, Closure $key, Closure $amount): array {
    $sums = [];
    foreach ($items as $item) {
        $k = $key($item);
        $sums[$k] = ($sums[$k] ?? 0) + $amount($item);
    }
    return $sums;
}

/** @return list<Account> */
function groupOrders(array $orders): array {
    $accounts = $byName = [];
    foreach ($orders as $o) {
        $a = $byName[$o->customer] ?? null;
        if ($a === null) $accounts[] = $byName[$o->customer] = $a = new Account($o->customer, count($accounts));
        $a->orders++;
        $a->grams += $o->grams;
        $a->zones |= 1 << $o->zone;
        $o->account = $a->index;
    }
    $visited = 0;
    foreach ($accounts as $a) $visited += bitCount($a->zones) + bitCount($a->zones >> 32);

    $zones = tally($orders, fn(Order $o): int => $o->zone, fn(Order $o): int => $o->grams);
    $top = 0;
    for ($z = 0; $z < ZONES; $z++) if (($zones[$z] ?? 0) > ($zones[$top] ?? 0)) $top = $z;
    // An array's key is a number or a text, so the pair of zone and service
    // is one number.
    $lanes = tally($orders, fn(Order $o): int => $o->zone * 4 + $o->service, fn(Order $o): int => 1);

    $words = $cells = [];
    foreach ($orders as $o) {
        foreach (explode(" ", $o->note) as $w) $words[$w] = ($words[$w] ?? 0) + 1;
        $cells[intdiv($o->x, 50) * 200 + intdiv($o->y, 50)] = true;
    }
    $word = "";
    $uses = 0;
    foreach ($words as $w => $n) {
        if ($n > $uses || $n === $uses && strcmp((string)$w, $word) < 0) {
            $word = (string)$w;
            $uses = $n;
        }
    }
    echo "group ", count($accounts), " $visited $top ", $zones[$top] ?? 0, " ", count($lanes), " ", max($lanes), " ",
        count($words), " $word $uses ", count($cells), "\n";
    return $accounts;
}

// ---------------------------------------------------------------- price

/** What a rule makes of a price in cents. */
interface Rule {
    public function apply(Order $o, int $cents): int;
}

final class Base implements Rule {
    public function __construct(private array $prices) {}

    public function apply(Order $o, int $cents): int {
        return $cents + $this->prices[$o->service];
    }
}

final class Weight implements Rule {
    public function __construct(private int $free, private int $perKilo) {}

    public function apply(Order $o, int $cents): int {
        return $o->grams > $this->free ? $cents + intdiv(($o->grams - $this->free) * $this->perKilo, 1000) : $cents;
    }
}

final class Distance implements Rule {
    public function __construct(private int $x, private int $y, private int $per100) {}

    public function apply(Order $o, int $cents): int {
        return $cents + intdiv((abs($o->x - $this->x) + abs($o->y - $this->y)) * $this->per100, 100);
    }
}

final class Surcharge implements Rule {
    public function __construct(private array $zones) {}

    public function apply(Order $o, int $cents): int {
        return $cents + $this->zones[$o->zone];
    }
}

final class Loyalty implements Rule {
    public function __construct(private array $accounts, private int $from, private int $percent) {}

    public function apply(Order $o, int $cents): int {
        return $this->accounts[$o->account]->orders >= $this->from ? $cents - intdiv($cents * $this->percent, 100) : $cents;
    }
}

function everyNth(int $n, int $percent): Closure {
    return fn(Order $o, int $cents): int => $o->id % $n === 0 ? $cents - intdiv($cents * $percent, 100) : $cents;
}

function heavy(int $from, int $percent): Closure {
    return fn(Order $o, int $cents): int => $o->grams > $from ? $cents - intdiv($cents * $percent, 100) : $cents;
}

function roundUp(int $step): Closure {
    return fn(Order $o, int $cents): int => intdiv($cents + $step - 1, $step) * $step;
}

/** One promotion that does what `$first` does, then `$second`. */
function chain(Closure $first, Closure $second): Closure {
    return fn(Order $o, int $cents): int => $second($o, $first($o, $cents));
}

function priceAll(array $orders, array $rules, Closure $promotion, array &$best): int {
    $sum = 0;
    foreach ($orders as $i => $o) {
        $cents = 0;
        foreach ($rules as $rule) $cents = $rule->apply($o, $cents);
        $cents = $promotion($o, $cents);
        $sum += $cents;
        if ($cents < $best[$i]) $best[$i] = $cents;
    }
    return $sum;
}

/** @return list<int> */
function priceOrders(array $orders, array $accounts): array {
    $best = array_fill(0, count($orders), 1 << 40);
    $check = 0;
    for ($t = 0; $t < TARIFFS; $t++) {
        $surcharges = [];
        for ($z = 0; $z < ZONES; $z++) $surcharges[] = ($z * 37 + $t * 11) % 90;
        $rules = [
            new Base([400 + 10 * $t, 900 - 20 * $t, 1200 - 30 * $t, 300 + 15 * $t]),
            new Weight(1000 + 500 * $t, 80 + 5 * $t),
            new Distance(1400 * $t, 10000 - 1400 * $t, 12 + $t),
            new Surcharge($surcharges),
        ];
        if ($t % 2 === 1) $rules[] = new Loyalty($accounts, 4 + $t, 3 + $t);
        $promotion = chain(chain(everyNth(7 + $t, 10), heavy(20000 - 500 * $t, 5)), roundUp(5));
        $check = mix($check, priceAll($orders, $rules, $promotion, $best));
    }
    echo "price ", array_sum($best), " $check\n";
    return $best;
}

// ---------------------------------------------------------------- sort

/** A binary heap whose first element is the one `$before` puts first. */
final class Heap {
    private array $items = [];
    public int $n = 0;

    public function __construct(private Closure $before) {}

    public function first(): mixed {
        return $this->items[0];
    }

    public function push(mixed $item): void {
        $before = $this->before;
        $i = $this->n++;
        while ($i > 0) {
            $up = ($i - 1) >> 1;
            if (!$before($item, $this->items[$up])) break;
            $this->items[$i] = $this->items[$up];
            $i = $up;
        }
        $this->items[$i] = $item;
    }

    public function pop(): mixed {
        $before = $this->before;
        $first = $this->items[0];
        $n = --$this->n;
        $last = $this->items[$n];
        for ($i = 0; ($child = 2 * $i + 1) < $n; $i = $child) {
            if ($child + 1 < $n && $before($this->items[$child + 1], $this->items[$child])) $child++;
            if (!$before($this->items[$child], $last)) break;
            $this->items[$i] = $this->items[$child];
        }
        $this->items[$i] = $last;
        return $first;
    }
}

/** The k elements that `$before` puts last, the first of them first. */
function largest(array $items, int $k, Closure $before): Generator {
    $heap = new Heap($before);
    foreach ($items as $item) {
        if ($heap->n < $k) {
            $heap->push($item);
        } elseif ($before($heap->first(), $item)) {
            $heap->pop();
            $heap->push($item);
        }
    }
    while ($heap->n > 0) yield $heap->pop();
}

final class Ranked {
    public function __construct(
        public readonly int $zone,
        public readonly int $cents,
        public readonly int $id,
        public readonly int $at,
    ) {}
}

/** @return list<Ranked> */
function sortOrders(array $orders, array $prices, array $accounts): array {
    $ranked = [];
    foreach ($orders as $i => $o) $ranked[] = new Ranked($o->zone, $prices[$i], $o->id, $i);
    usort($ranked, fn(Ranked $a, Ranked $b): int => $a->zone <=> $b->zone ?: $b->cents <=> $a->cents ?: $a->id <=> $b->id);
    $check = $names = $heaviest = $loyal = 0;
    foreach ($ranked as $r) $check = mix($check, $r->id);
    usort($accounts, fn(Account $a, Account $b): int => strcmp($a->name, $b->name));
    foreach ($accounts as $a) $names = mix($names, $a->index);
    foreach (largest($orders, 1000, fn(Order $a, Order $b): bool => $a->grams < $b->grams || $a->grams === $b->grams && $a->id < $b->id) as $o) {
        $heaviest = mix($heaviest, $o->id);
    }
    foreach (largest($accounts, 1000, fn(Account $a, Account $b): bool => $a->grams < $b->grams || $a->grams === $b->grams && $a->index < $b->index) as $a) {
        $loyal = mix($loyal, $a->index);
    }
    echo "sort $check $names $heaviest $loyal\n";
    return $ranked;
}

// ---------------------------------------------------------------- index

final class Node {
    public ?Node $left = null;
    public ?Node $right = null;

    public function __construct(public int $key, public int $at) {}
}

final class Tree {
    public ?Node $root = null;

    /** Adds a node and gives its depth. */
    public function insert(int $key, int $at): int {
        $n = $this->root;
        if ($n === null) {
            $this->root = new Node($key, $at);
            return 1;
        }
        for ($depth = 2;; $depth++) {
            if ($key < $n->key) {
                if ($n->left === null) {
                    $n->left = new Node($key, $at);
                    return $depth;
                }
                $n = $n->left;
            } else {
                if ($n->right === null) {
                    $n->right = new Node($key, $at);
                    return $depth;
                }
                $n = $n->right;
            }
        }
    }

    public function find(int $key): ?Node {
        $n = $this->root;
        while ($n !== null && $n->key !== $key) $n = $key < $n->key ? $n->left : $n->right;
        return $n;
    }

    public function remove(int $key): bool {
        $parent = null;
        $n = $this->root;
        while ($n !== null && $n->key !== $key) {
            $parent = $n;
            $n = $key < $n->key ? $n->left : $n->right;
        }
        if ($n === null) return false;
        if ($n->left !== null && $n->right !== null) {
            // The smallest of the right side takes this node's place.
            $above = $n;
            $least = $n->right;
            while ($least->left !== null) {
                $above = $least;
                $least = $least->left;
            }
            $n->key = $least->key;
            $n->at = $least->at;
            if ($above === $n) $above->right = $least->right;
            else $above->left = $least->right;
            return true;
        }
        $child = $n->left ?? $n->right;
        if ($parent === null) $this->root = $child;
        elseif ($parent->left === $n) $parent->left = $child;
        else $parent->right = $child;
        return true;
    }
}

function walk(?Node $n, int $check): int {
    return $n === null ? $check : walk($n->right, mix(walk($n->left, $check), $n->at));
}

function keyOf(int $id): int {
    return $id * 2654435761 % 4294967296;
}

function indexOrders(array $orders, int $size): void {
    $tree = new Tree();
    $depth = $found = $sum = $removed = 0;
    foreach ($orders as $i => $o) $depth = max($depth, $tree->insert(keyOf($o->id), $i));
    for ($q = 0; $q < 2 * $size; $q++) {
        $n = $tree->find(keyOf($q));
        if ($n !== null) {
            $found++;
            $sum += $n->at;
        }
    }
    for ($q = 0; $q < $size; $q += 2) if ($tree->remove(keyOf($q))) $removed++;
    echo "index $depth $found $sum $removed ", walk($tree->root, 0), "\n";
}

// ---------------------------------------------------------------- route

// Coordinates are floats here: with whole numbers the tracing JIT of PHP
// 8.6.1 compiles the loops of `plan` wrong, and the tours come out too long.
const HUB = 5000.0;

/**
 * The stops from the hub and back: each time the nearest one next, then
 * pairs of legs crossed over while that makes the tour shorter. `$x` and
 * `$y` hold the hub at both ends; `$ids` holds 0 there.
 */
function plan(array $x, array $y, array $ids): array {
    $n = count($x) - 2;
    for ($i = 1; $i <= $n; $i++) {
        $fx = $x[$i - 1];
        $fy = $y[$i - 1];
        $best = $i;
        $least = INF;
        for ($j = $i; $j <= $n; $j++) {
            $dx = $x[$j] - $fx;
            $dy = $y[$j] - $fy;
            $d = $dx * $dx + $dy * $dy;
            if ($d < $least) {
                $least = $d;
                $best = $j;
            }
        }
        [$x[$i], $x[$best]] = [$x[$best], $x[$i]];
        [$y[$i], $y[$best]] = [$y[$best], $y[$i]];
        [$ids[$i], $ids[$best]] = [$ids[$best], $ids[$i]];
    }
    $better = true;
    for ($pass = 0; $better && $pass < 4; $pass++) {
        $better = false;
        for ($i = 1; $i < $n; $i++) {
            $ax = $x[$i - 1];
            $ay = $y[$i - 1];
            $bx = $x[$i];
            $by = $y[$i];
            $ab = sqrt(($ax - $bx) * ($ax - $bx) + ($ay - $by) * ($ay - $by));
            $cx = $x[$i + 1];
            $cy = $y[$i + 1];
            for ($j = $i + 1; $j <= $n; $j++) {
                $dx = $x[$j + 1];
                $dy = $y[$j + 1];
                $ac = sqrt(($ax - $cx) * ($ax - $cx) + ($ay - $cy) * ($ay - $cy));
                $bd = sqrt(($bx - $dx) * ($bx - $dx) + ($by - $dy) * ($by - $dy));
                $cd = sqrt(($cx - $dx) * ($cx - $dx) + ($cy - $dy) * ($cy - $dy));
                if ($ac + $bd < $ab + $cd - 0.0000001) {
                    for ($l = $i, $r = $j; $l < $r; $l++, $r--) {
                        [$x[$l], $x[$r]] = [$x[$r], $x[$l]];
                        [$y[$l], $y[$r]] = [$y[$r], $y[$l]];
                        [$ids[$l], $ids[$r]] = [$ids[$r], $ids[$l]];
                    }
                    $bx = $cx;
                    $by = $cy;
                    $ab = $ac;
                    $better = true;
                }
                $cx = $dx;
                $cy = $dy;
            }
        }
    }
    $length = 0.0;
    $check = 0;
    for ($i = 1; $i <= $n + 1; $i++) {
        $dx = $x[$i - 1] - $x[$i];
        $dy = $y[$i - 1] - $y[$i];
        $length += sqrt($dx * $dx + $dy * $dy);
        if ($i <= $n) $check = mix($check, $ids[$i]);
    }
    return [(int)floor($length * 1000), $check];
}

/** The results of every fourth tour from `$first`, packed in a text. */
function planTours(array $tours, int $first): string {
    $out = "";
    for ($i = $first; $i < count($tours); $i += THREADS) $out .= pack("q2", ...plan(...$tours[$i]));
    return $out;
}

function routeOrders(array $orders, array $ranked): void {
    $tours = [];
    $n = count($ranked);
    for ($start = 0; $start < $n; $start = $i) {
        $x = $y = [HUB];
        $ids = [0];
        for ($i = $start; $i < $n && $i - $start < TOUR && $ranked[$i]->zone === $ranked[$start]->zone; $i++) {
            $o = $orders[$ranked[$i]->at];
            $x[] = (float)$o->x;
            $y[] = (float)$o->y;
            $ids[] = $o->id;
        }
        $x[] = $y[] = HUB;
        $ids[] = 0;
        $tours[] = [$x, $y, $ids];
    }
    // Each process sends its results through a pair of sockets.
    $children = [];
    for ($w = 1; $w < THREADS; $w++) {
        [$ours, $theirs] = stream_socket_pair(STREAM_PF_UNIX, STREAM_SOCK_STREAM, 0);
        $pid = pcntl_fork();
        if ($pid === -1) throw new RuntimeException("no process");
        if ($pid === 0) {
            fwrite($theirs, planTours($tours, $w));
            fclose($theirs);
            // Ends at once: what the parent has printed or holds isn't ours.
            posix_kill(getmypid(), SIGKILL);
        }
        fclose($theirs);
        $children[$w] = [$ours, $pid];
    }
    $parts = [unpack("q*", planTours($tours, 0))];
    foreach ($children as $w => [$from, $pid]) {
        $parts[$w] = unpack("q*", stream_get_contents($from));
        pcntl_waitpid($pid, $status);
    }
    $plans = [];
    foreach ($parts as $w => $part) {
        foreach (array_chunk($part, 2) as $k => $plan) $plans[$k * THREADS + $w] = $plan;
    }
    ksort($plans);
    $millis = $check = 0;
    foreach ($plans as [$length, $c]) {
        $millis += $length;
        $check = mix($check, $c);
    }
    echo "route ", count($tours), " $millis $check\n";
}

// ---------------------------------------------------------------- track

enum State {
    case Booked;
    case Loaded;
    case Moving;
    case Held;
    case Delivered;
}

/** A bounded queue between fibers: a fiber that finds it full waits. */
final class Channel {
    public array $items = [];
    public array $waiting = [];

    public function __construct(private int $capacity) {}

    public function isFull(): bool {
        return count($this->items) >= $this->capacity;
    }

    public function send(mixed $v): void {
        while ($this->isFull()) {
            $this->waiting[] = Fiber::getCurrent();
            Fiber::suspend();
        }
        $this->items[] = $v;
    }
}

final class Depot {
    public int $parcels = 0;
    public int $minutes = 0;
}

/** What happens to a parcel in at most 24 scans. */
function journey(int $id): array {
    $dice = new Dice($id + 1);
    $state = State::Booked;
    $minutes = 0;
    for ($k = 0; $k < 24 && $state !== State::Delivered; $k++) {
        $roll = $dice->next(240);
        $event = $roll % 4;
        $minutes += $roll >> 2;
        switch ($state) {
            case State::Booked:
                if ($event !== 0) $state = State::Loaded;
                break;
            case State::Loaded:
                $state = $event === 1 ? State::Held : State::Moving;
                break;
            case State::Moving:
                if ($event === 3) $state = State::Held;
                elseif ($event === 2) $state = State::Delivered;
                break;
            case State::Held:
                $minutes += 30;
                $state = State::Moving;
                break;
        }
    }
    return [$minutes, $state === State::Delivered];
}

function trackOrders(array $orders): void {
    $depots = [];
    for ($d = 0; $d < DEPOTS; $d++) $depots[] = new Depot();
    $arrivals = new Channel(1024);
    $minutes = $longest = $delivered = $spread = $check = $received = $started = 0;
    $hours = array_fill(0, 64, 0);
    $total = count($orders);
    while ($received < $total) {
        // Start fibers while the channel has room, then empty it and wake
        // those that waited for room.
        while ($started < $total && !$arrivals->isFull()) {
            $o = $orders[$started++];
            $id = $o->id;
            $depot = $depots[$o->zone % DEPOTS];
            (new Fiber(static function () use ($id, $depot, $arrivals): void {
                $a = journey($id);
                $depot->parcels++;
                $depot->minutes += $a[0];
                $arrivals->send($a);
            }))->start();
        }
        $items = $arrivals->items;
        $arrivals->items = [];
        foreach ($items as [$late, $arrived]) {
            $received++;
            $minutes += $late;
            if ($late > $longest) $longest = $late;
            if ($arrived) $delivered++;
            $hours[intdiv($late, 60)]++;
        }
        $waiting = $arrivals->waiting;
        $arrivals->waiting = [];
        foreach ($waiting as $f) $f->resume();
    }
    foreach ($hours as $n) $spread = mix($spread, $n);
    foreach ($depots as $d) $check = mix($check, $d->parcels * 1000003 + $d->minutes);
    echo "track $minutes $longest $delivered $spread $check\n";
}

// ---------------------------------------------------------------- report

function textToJson(string $s): string {
    return '"' . strtr($s, ['"' => '\\"', "\\" => "\\\\"]) . '"';
}

function writeJson(mixed $v, string &$out): void {
    if (is_int($v)) {
        $out .= $v;
    } elseif (is_string($v)) {
        $out .= textToJson($v);
    } elseif (is_bool($v)) {
        $out .= $v ? "true" : "false";
    } elseif (array_is_list($v)) {
        $out .= "[";
        foreach ($v as $i => $item) {
            if ($i > 0) $out .= ",";
            writeJson($item, $out);
        }
        $out .= "]";
    } else {
        $mark = "{";
        foreach ($v as $key => $item) {
            $out .= $mark . textToJson($key) . ":";
            writeJson($item, $out);
            $mark = ",";
        }
        $out .= "}";
    }
}

final class JsonReader {
    private int $at = 0;

    public function __construct(private string $text) {}

    private function bad(): UnexpectedValueException {
        return new UnexpectedValueException("not JSON at byte $this->at");
    }

    private function peek(): string {
        return $this->text[$this->at] ?? "";
    }

    private function expect(string $c): void {
        if ($this->peek() !== $c) throw $this->bad();
        $this->at++;
    }

    private function string(): string {
        $this->expect('"');
        $out = "";
        while (true) {
            $n = strcspn($this->text, '"\\', $this->at);
            $part = substr($this->text, $this->at, $n);
            $this->at += $n + 1;
            $c = $this->text[$this->at - 1] ?? throw $this->bad();
            if ($c === '"') return $out === "" ? $part : $out . $part;
            $out .= $part . $this->peek();
            $this->at++;
        }
    }

    private function word(string $w, bool $on): bool {
        if (substr_compare($this->text, $w, $this->at, strlen($w)) !== 0) throw $this->bad();
        $this->at += strlen($w);
        return $on;
    }

    public function value(): mixed {
        switch ($this->peek()) {
            case "{":
                $v = [];
                do {
                    $this->at++;
                    $key = $this->string();
                    $this->expect(":");
                    $v[$key] = $this->value();
                } while ($this->peek() === ",");
                $this->expect("}");
                return $v;
            case "[":
                $v = [];
                if (($this->text[$this->at + 1] ?? "") === "]") {
                    $this->at += 2;
                    return $v;
                }
                do {
                    $this->at++;
                    $v[] = $this->value();
                } while ($this->peek() === ",");
                $this->expect("]");
                return $v;
            case '"':
                return $this->string();
            case "t":
                return $this->word("true", true);
            case "f":
                return $this->word("false", false);
        }
        $n = strspn($this->text, "0123456789", $this->at);
        if ($n === 0) throw $this->bad();
        $this->at += $n;
        return (int)substr($this->text, $this->at - $n, $n);
    }
}

final class Totals {
    public int $values = 0;
    public int $numbers = 0;
    public int $texts = 0;
    public int $flags = 0;

    public function count(mixed $v): void {
        $this->values++;
        if (is_int($v)) $this->numbers += $v;
        elseif (is_string($v)) $this->texts += strlen($v);
        elseif (is_bool($v)) $this->flags += (int)$v;
        else foreach ($v as $item) $this->count($item);
    }
}

function reportOrders(array $orders, array $ranked): void {
    $zones = $parcels = [];
    $cents = 0;
    foreach ($ranked as $i => $r) {
        $cents += $r->cents;
        if (count($parcels) < LISTED) {
            $o = $orders[$r->at];
            $parcels[] = ["id" => $o->id, "customer" => $o->customer, "cents" => $r->cents, "heavy" => $o->grams > 20000, "note" => $o->note];
        }
        if (!isset($ranked[$i + 1]) || $ranked[$i + 1]->zone !== $r->zone) {
            $zones[] = ["zone" => $r->zone, "cents" => $cents, "parcels" => $parcels];
            $parcels = [];
            $cents = 0;
        }
    }
    $out = "";
    writeJson($zones, $out);
    file_put_contents(REPORT, $out);
    $text = file_get_contents(REPORT);
    unlink(REPORT);
    $t = new Totals();
    $t->count((new JsonReader($text))->value());
    echo "report ", strlen($text), " $t->values $t->numbers $t->texts $t->flags\n";
}

// ----------------------------------------------------------------

function lap(string $step): void {
    static $last = 0;
    $now = hrtime(true);
    if ($step !== "") fwrite(STDERR, $step . " " . intdiv($now - $last, 1000) . "\n");
    $last = hrtime(true);
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
lap("");
$text = writeOrders($size);
echo "write ", strlen($text), "\n";
lap("write");
$orders = parseOrders($text);
lap("parse");
$accounts = groupOrders($orders);
lap("group");
$prices = priceOrders($orders, $accounts);
lap("price");
$ranked = sortOrders($orders, $prices, $accounts);
lap("sort");
indexOrders($orders, $size);
lap("index");
routeOrders($orders, $ranked);
lap("route");
trackOrders($orders);
lap("track");
reportOrders($orders, $ranked);
lap("report");
