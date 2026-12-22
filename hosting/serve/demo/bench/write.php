<?php
// Benchmark page: read, change and write a JSON file (like a guestbook).
$file = __DIR__ . '/../data/bench.json';
$all = json_decode(@file_get_contents($file) ?: '[]', true) ?: [];
$all[] = ['n' => count($all), 'at' => time()];
$all = array_slice($all, -50);
file_put_contents($file, json_encode($all), LOCK_EX);
echo "<!doctype html><title>Write</title><p>" . count($all) . " entries</p>\n";
