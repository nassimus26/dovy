<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in PHP, written as main.dovy is: explode, an array of route
// objects by name, a sorted array of latencies.

final class Route {
    public int $count = 0;
    public int $errors = 0;
    public int $total = 0;
    public int $worst = 0;
    public function __construct(public string $name) {}
}

function make_log(int $size): string {
    $methods = ['GET', 'GET', 'GET', 'POST', 'PUT', 'DELETE'];
    $paths = ['/api/users', '/api/orders', '/api/items', '/api/carts', '/static/app.js', '/health'];
    $text = '';
    $x = 1;
    for ($i = 0; $i < $size; $i++) {
        $x = $x * 48271 % 2147483647;
        $second = intdiv($i * 86400, $size);
        $path = $paths[intdiv($x, 120) % 6];
        $roll = intdiv($x, 7) % 100;
        $status = $roll < 90 ? 200 : ($roll < 94 ? 404 : ($roll < 97 ? 500 : 503));
        $micros = 100 + intdiv($x, 3) % 5000 + ($status >= 500 ? 20000 : 0);
        $text .= sprintf('2026-12-11T%02d:%02d:%02dZ host-%d ', intdiv($second, 3600), intdiv($second, 60) % 60, $second % 60, $x % 20);
        $text .= $methods[intdiv($x, 20) % 6];
        $text .= ' ';
        $text .= $path;
        if (str_starts_with($path, '/api/')) $text .= '/' . (intdiv($x, 720) % 100000);
        $text .= " $status $micros\n";
    }
    return $text;
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$text = make_log($size);
$routes = [];
$hosts = [];
$hours = array_fill(0, 24, 0);
$latencies = [];
$errors = 0;
foreach (explode("\n", $text) as $line) {
    if ($line === '') continue;
    $fields = explode(' ', $line);
    $parts = explode('/', $fields[3]);
    $path = count($parts) === 4 ? "/$parts[1]/$parts[2]/:id" : $fields[3];
    $key = "$fields[2] $path";
    $status = (int)$fields[4];
    $micros = (int)$fields[5];
    $route = $routes[$key] ?? null;
    if ($route === null) {
        $route = new Route($key);
        $routes[$key] = $route;
    }
    $route->count++;
    $route->total += $micros;
    if ($micros > $route->worst) $route->worst = $micros;
    if ($status >= 500) {
        $route->errors++;
        $errors++;
        $hosts[$fields[1]] = ($hosts[$fields[1]] ?? 0) + 1;
    }
    $hours[(int)substr($fields[0], 11, 2)]++;
    $latencies[] = $micros;
}
sort($latencies);
$n = count($latencies);
echo $n, ' ', count($routes), ' ', $errors, ' ', $latencies[intdiv($n, 2)], ' ', $latencies[intdiv($n * 99, 100)], "\n";
$busiest = array_values($routes);
usort($busiest, fn($a, $b) => $a->count !== $b->count ? $b->count <=> $a->count : strcmp($a->name, $b->name));
foreach (array_slice($busiest, 0, 5) as $r) {
    echo $r->name, ' ', $r->count, ' ', $r->errors, ' ', intdiv($r->total, $r->count), ' ', $r->worst, "\n";
}
$worstHost = '';
$worstCount = 0;
foreach ($hosts as $host => $c) {
    if ($c > $worstCount || ($c === $worstCount && strcmp($host, $worstHost) < 0)) {
        $worstHost = $host;
        $worstCount = $c;
    }
}
$hour = 0;
for ($h = 0; $h < 24; $h++) {
    if ($hours[$h] > $hours[$hour]) $hour = $h;
}
echo $worstHost, ' ', $worstCount, ' ', $hour, ' ', $hours[$hour], "\n";
