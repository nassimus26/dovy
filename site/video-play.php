<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
declare(strict_types=1);

// POST /video-play.php with v=<name>: adds one to that video's counter for
// today (see recordPlay in download-stats.php) and answers 204. Sent by
// video-count.js when a visitor starts a video.

require __DIR__ . '/download-stats.php';
ini_set('display_errors', '0');
header('Cache-Control: no-store');
header('X-Robots-Tag: noindex');

if (($_SERVER['REQUEST_METHOD'] ?? '') !== 'POST') {
    header('Allow: POST');
    http_response_code(405);
    exit;
}
$name = $_POST['v'] ?? '';
if (!is_string($name) || !isset(DOVY_VIDEOS[$name])) {
    http_response_code(404);
    exit;
}
// Only the site's own pages count: a page elsewhere cannot add to it.
if (!in_array($_SERVER['HTTP_SEC_FETCH_SITE'] ?? 'same-origin', ['same-origin', 'none'], true)) {
    http_response_code(403);
    exit;
}
recordPlay($name, (string)($_SERVER['HTTP_USER_AGENT'] ?? ''), (string)($_SERVER['REMOTE_ADDR'] ?? ''));
http_response_code(204);
