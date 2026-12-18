<?php
// Benchmark page: the smallest dynamic page.
$name = isset($_GET['name']) ? $_GET['name'] : 'world';
echo "<!doctype html><title>Hello</title><p>Hello, " . htmlspecialchars($name) . "!</p>\n";
