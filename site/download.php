<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
declare(strict_types=1);

// /download.php?f=<release file>[&v=<version>][&from=installer|site][&count=1]
// Counts the download (see download-stats.php for what is kept), then sends
// the visitor to the file on GitHub. With count=1, used by the install
// scripts, it only counts and answers 204: the scripts fetch the file from
// GitHub themselves, so an installation never depends on this page.

require __DIR__ . '/download-stats.php';
ini_set('display_errors', '0');
header('Cache-Control: no-store');
header('X-Robots-Tag: noindex');
header('Referrer-Policy: no-referrer');

$asset = $_GET['f'] ?? '';
$version = $_GET['v'] ?? 'latest';
if (!is_string($asset) || !preg_match(DOVY_ASSET, $asset) ||
    !is_string($version) || ($version !== 'latest' && !preg_match(DOVY_VERSION, $version))) {
    http_response_code(404);
    header('Content-Type: text/plain; charset=utf-8');
    exit("No such download. The releases are at https://github.com/" . DOVY_REPO . "/releases\n");
}
$countOnly = ($_GET['count'] ?? '') === '1';
$source = ($_GET['from'] ?? '') === 'installer' || $countOnly ? 'installer' : 'site';
// The checksum file comes with every archive: counting it would count each installation twice.
if (in_array($_SERVER['REQUEST_METHOD'] ?? 'GET', ['GET', 'POST'], true) && $asset !== 'SHA256SUMS') {
    recordDownload($asset, $version, $source, (string)($_SERVER['HTTP_USER_AGENT'] ?? ''), (string)($_SERVER['REMOTE_ADDR'] ?? ''));
}
if ($countOnly) {
    http_response_code(204);
    exit;
}
header('Location: ' . assetUrl($asset, $version), true, 302);
