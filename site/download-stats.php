<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
declare(strict_types=1);

// Download statistics for dovy.cc: counters per day, file, version, operating
// system, processor, country and source. No address and no single request is
// kept: a download only adds one to a counter. The address is used once, in
// memory, to find the country in a local table (no outside service is asked).

const DOVY_REPO = 'nassimus26/dovy';
const DOVY_ASSET = '/^(?:dovy(?:-(?:db|cache|stream|serve))?-(?:linux|macos|windows)-(?:x64|arm64)(?:-musl)?\.(?:tar\.gz|zip)|dovy\.vsix|dovy-intellij\.zip|SHA256SUMS|dovy[-_][A-Za-z0-9._+~-]{1,60}\.(?:deb|rpm))$/';
const DOVY_VERSION = '/^v[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}$/';

function statsDir(): string {
    $dir = dirname(__DIR__) . '/.dovy-newsletter';
    if (!is_dir($dir)) {
        umask(0077);
        if (!mkdir($dir, 0700) && !is_dir($dir)) throw new RuntimeException('Cannot initialize storage');
    }
    return $dir;
}

function statsOpen(string $file, string $schema): PDO {
    umask(0077);
    $db = new PDO('sqlite:' . statsDir() . '/' . $file, null, null, [
        PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION, PDO::ATTR_TIMEOUT => 5,
        PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC]);
    $db->exec($schema);
    return $db;
}

function statsDb(): PDO {
    static $db;
    return $db ??= statsOpen('downloads.sqlite',
        'CREATE TABLE IF NOT EXISTS download(day TEXT NOT NULL, asset TEXT NOT NULL, version TEXT NOT NULL,
            os TEXT NOT NULL, arch TEXT NOT NULL, country TEXT NOT NULL, source TEXT NOT NULL, n INTEGER NOT NULL,
            PRIMARY KEY(day, asset, version, os, arch, country, source)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS cache(name TEXT PRIMARY KEY, at INTEGER NOT NULL, body TEXT NOT NULL)');
}

function geoDb(): PDO {
    static $db;
    return $db ??= statsOpen('geo.sqlite',
        'CREATE TABLE IF NOT EXISTS span(family INTEGER NOT NULL, first BLOB NOT NULL, last BLOB NOT NULL,
            country TEXT NOT NULL, PRIMARY KEY(family, first)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS info(name TEXT PRIMARY KEY, value TEXT NOT NULL)');
}

/** The two-letter country of an address, or '' when the table does not know it. */
function countryOf(string $address): string {
    $packed = @inet_pton($address);
    if ($packed === false) return '';
    // An IPv4 address written as IPv6 (::ffff:a.b.c.d) is looked up as IPv4.
    if (strlen($packed) === 16 && str_starts_with($packed, str_repeat("\0", 10) . "\xff\xff")) {
        $packed = substr($packed, 12);
    }
    try {
        $q = geoDb()->prepare('SELECT last, country FROM span WHERE family=? AND first<=? ORDER BY first DESC LIMIT 1');
        $q->bindValue(1, strlen($packed), PDO::PARAM_INT);
        $q->bindValue(2, $packed, PDO::PARAM_LOB);
        $q->execute();
        $row = $q->fetch();
        if (!$row) return '';
        $last = is_resource($row['last']) ? stream_get_contents($row['last']) : (string)$row['last'];
        return strcmp($last, $packed) >= 0 ? $row['country'] : '';
    } catch (Throwable) {
        return '';
    }
}

/** [operating system, processor] of a download: from the file's name, else from the browser. */
function platformOf(string $asset, string $agent): array {
    if (preg_match('/-(linux|macos|windows)-(x64|arm64)[.-]/', $asset, $m)) return [$m[1], $m[2]];
    if (preg_match('/\.(deb|rpm)$/', $asset)) {
        return ['linux', preg_match('/arm64|aarch64/', $asset) ? 'arm64' : (preg_match('/amd64|x86_64/', $asset) ? 'x64' : '')];
    }
    $os = match (true) {
        (bool)preg_match('/Android/i', $agent) => 'android',
        (bool)preg_match('/iPhone|iPad|iPod/i', $agent) => 'ios',
        (bool)preg_match('/Windows|PowerShell/i', $agent) => 'windows',
        (bool)preg_match('/Macintosh|Mac OS X|Darwin/i', $agent) => 'macos',
        (bool)preg_match('/Linux|X11|CrOS/i', $agent) => 'linux',
        default => '',
    };
    $arch = preg_match('/arm64|aarch64/i', $agent) ? 'arm64' : (preg_match('/x86_64|x64|Win64|amd64/i', $agent) ? 'x64' : '');
    return [$os, $arch];
}

/** Adds one to the counter of this download. Never throws: a download must not fail because of statistics. */
function recordDownload(string $asset, string $version, string $source, string $agent, string $address): void {
    try {
        if (preg_match('/bot\b|crawl|spider|slurp|preview|monitor|scan/i', $agent)) return;
        [$os, $arch] = platformOf($asset, $agent);
        $q = statsDb()->prepare('INSERT INTO download VALUES (?,?,?,?,?,?,?,1)
            ON CONFLICT(day, asset, version, os, arch, country, source) DO UPDATE SET n=n+1');
        $q->execute([gmdate('Y-m-d'), $asset, $version, $os, $arch, countryOf($address), $source]);
    } catch (Throwable $failure) {
        error_log('Dovy downloads: ' . get_class($failure));
    }
}

function assetUrl(string $asset, string $version): string {
    $base = 'https://github.com/' . DOVY_REPO . '/releases/';
    return $base . ($version === 'latest' ? 'latest/download/' : 'download/' . $version . '/') . $asset;
}

function httpGet(string $url, ?string $toFile = null, int $seconds = 6): string|bool {
    // DOVY_OFFLINE is set by tools/test_newsletter.py, which makes no outside request.
    if (!function_exists('curl_init') || getenv('DOVY_OFFLINE')) return false;
    $c = curl_init($url);
    $out = $toFile === null ? null : fopen($toFile, 'wb');
    curl_setopt_array($c, [CURLOPT_FOLLOWLOCATION => true, CURLOPT_MAXREDIRS => 3, CURLOPT_TIMEOUT => $seconds,
        CURLOPT_CONNECTTIMEOUT => 5, CURLOPT_USERAGENT => 'dovy.cc', CURLOPT_PROTOCOLS => CURLPROTO_HTTPS,
        CURLOPT_FAILONERROR => true] + ($out ? [CURLOPT_FILE => $out] : [CURLOPT_RETURNTRANSFER => true]));
    $result = curl_exec($c);
    if ($out) fclose($out);
    return $result;
}

/**
 * Replaces the country table with this month's DB-IP Lite country list
 * (https://db-ip.com, CC BY 4.0: the admin page credits it). Returns the
 * number of ranges loaded. $from names a local .csv or .csv.gz, for tests.
 */
function loadCountries(?string $from = null): int {
    @set_time_limit(300);
    $file = $from;
    if ($file === null) {
        $file = statsDir() . '/countries.csv.gz';
        $got = false;
        foreach ([time(), strtotime('first day of last month')] as $when) {
            $got = httpGet('https://download.db-ip.com/free/dbip-country-lite-' . gmdate('Y-m', $when) . '.csv.gz', $file, 120);
            if ($got !== false && filesize($file) > 100000) break;
            $got = false;
        }
        if ($got === false) {
            @unlink($file);
            throw new RuntimeException('Cannot download the country list');
        }
    }
    $in = gzopen($file, 'rb');
    if (!$in) throw new RuntimeException('Cannot read the country list');
    $db = geoDb();
    $db->exec('BEGIN IMMEDIATE');
    try {
        $db->exec('DELETE FROM span');
        $q = $db->prepare('INSERT OR REPLACE INTO span VALUES (?,?,?,?)');
        $count = 0;
        while (($row = fgetcsv($in, 200, ',', '"', '')) !== false) {
            if (count($row) < 3 || !preg_match('/^[A-Z]{2}$/', $row[2])) continue;
            $first = @inet_pton($row[0]);
            $last = @inet_pton($row[1]);
            if ($first === false || $last === false || strlen($first) !== strlen($last)) continue;
            $q->bindValue(1, strlen($first), PDO::PARAM_INT);
            $q->bindValue(2, $first, PDO::PARAM_LOB);
            $q->bindValue(3, $last, PDO::PARAM_LOB);
            $q->bindValue(4, $row[2]);
            $q->execute();
            $count++;
        }
        if ($count < ($from === null ? 100000 : 1)) throw new RuntimeException('The country list is incomplete');
        $db->prepare('INSERT OR REPLACE INTO info VALUES (?,?)')->execute(['loaded', gmdate('Y-m-d')]);
        $db->exec('COMMIT');
    } catch (Throwable $failure) {
        $db->exec('ROLLBACK');
        throw $failure;
    } finally {
        gzclose($in);
        if ($from === null) @unlink($file);
    }
    return $count;
}

/** [date loaded or '', number of ranges] of the country table. */
function countriesState(): array {
    try {
        $loaded = geoDb()->query("SELECT value FROM info WHERE name='loaded'")->fetchColumn();
        return [$loaded ?: '', (int)geoDb()->query('SELECT count(*) FROM span')->fetchColumn()];
    } catch (Throwable) {
        return ['', 0];
    }
}

/**
 * Downloads counted by GitHub itself, per release and file: every download of
 * a release file, package managers included, but with no country. Kept one hour.
 * Returns [tag => [file => count]], or [] when GitHub cannot be reached.
 */
function githubCounts(): array {
    try {
        $row = statsDb()->query("SELECT at, body FROM cache WHERE name='github'")->fetch();
        if ($row && $row['at'] > time() - 3600) return json_decode($row['body'], true) ?: [];
        $body = httpGet('https://api.github.com/repos/' . DOVY_REPO . '/releases?per_page=20');
        $releases = is_string($body) ? json_decode($body, true) : null;
        if (!is_array($releases)) return $row ? (json_decode($row['body'], true) ?: []) : [];
        $counts = [];
        foreach ($releases as $release) {
            if (!is_array($release) || !is_string($release['tag_name'] ?? null)) continue;
            foreach ($release['assets'] ?? [] as $asset) {
                $counts[$release['tag_name']][(string)$asset['name']] = (int)$asset['download_count'];
            }
        }
        statsDb()->prepare('INSERT OR REPLACE INTO cache VALUES (?,?,?)')->execute(['github', time(), json_encode($counts)]);
        return $counts;
    } catch (Throwable) {
        return [];
    }
}

/** Counter totals since $since (a Y-m-d day, or '' for all), grouped by one column, largest first. */
function downloadTotals(string $column, string $since): array {
    if (!in_array($column, ['day', 'asset', 'version', 'os', 'arch', 'country', 'source'], true)) return [];
    $order = $column === 'day' ? 'day' : 'total DESC, ' . $column;
    $q = statsDb()->prepare("SELECT $column AS name, sum(n) AS total FROM download WHERE day>=? GROUP BY $column ORDER BY $order");
    $q->execute([$since]);
    $totals = [];
    foreach ($q as $row) $totals[(string)$row['name']] = (int)$row['total'];
    return $totals;
}

function countryName(string $code): string {
    if ($code === '') return 'Unknown';
    $name = class_exists('Locale') ? Locale::getDisplayRegion('-' . $code, 'en') : '';
    return $name !== '' && $name !== $code ? $name : $code;
}

/** A horizontal bar chart as SVG, with no inline style (the pages forbid it). $bars is [label => count]. */
function barChart(array $bars, string $title): string {
    $esc = fn(string $s): string => htmlspecialchars($s, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8');
    if (!$bars) return '<p>No downloads counted in this period.</p>';
    $max = max(1, max($bars));
    $sum = array_sum($bars);
    $row = 26;
    $height = count($bars) * $row + 6;
    $svg = '<svg class="dl-chart" role="img" aria-label="' . $esc($title) . '" viewBox="0 0 720 ' . $height
        . '" width="100%" font-size="13" fill="currentColor">';
    $y = 4;
    foreach ($bars as $label => $count) {
        $width = max(2, (int)round(380 * $count / $max));
        $share = $sum > 0 ? round(100 * $count / $sum) : 0;
        $svg .= '<text x="212" y="' . ($y + 15) . '" text-anchor="end">' . $esc(mb_strimwidth((string)$label, 0, 30, '…')) . '</text>'
            . '<rect x="222" y="' . ($y + 2) . '" width="' . $width . '" height="18" rx="3" fill="#2f7de1"/>'
            . '<text x="' . (230 + $width) . '" y="' . ($y + 15) . '">' . number_format($count) . ' (' . $share . '%)</text>';
        $y += $row;
    }
    return $svg . '</svg>';
}
