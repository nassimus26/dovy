<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
declare(strict_types=1);

// Download statistics for dovy.cc: counters per day, file, version, operating
// system, processor, country and source. No address and no single request is
// kept: a download only adds one to a counter. The address is used once, in
// memory, to find the country in a local table (no outside service is asked).
// The plays of the site's videos are counted the same way, per day, video and country.

const DOVY_REPO = 'nassimus26/dovy';
const DOVY_ASSET = '/^(?:dovy(?:-(?:db|cache|stream|serve))?-(?:linux|macos|windows)-(?:x64|arm64)(?:-musl)?\.(?:tar\.gz|zip)|dovy\.vsix|dovy-intellij\.zip|SHA256SUMS|dovy[-_][A-Za-z0-9._+~-]{1,60}\.(?:deb|rpm))$/';
/** The videos whose plays are counted: the data-video of the player => the name in the admin. */
const DOVY_VIDEOS = ['dovy' => 'Dovy presentation', 'dovy-short' => 'Dovy, fast and readable', 'dovy-db' => 'Dovy-DB', 'dovy-broker' => 'Dovy-Broker', 'dovy-flow' => 'Dovy-Flow'];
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
         CREATE TABLE IF NOT EXISTS video(day TEXT NOT NULL, name TEXT NOT NULL, country TEXT NOT NULL,
            n INTEGER NOT NULL, PRIMARY KEY(day, name, country)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS cache(name TEXT PRIMARY KEY, at INTEGER NOT NULL, body TEXT NOT NULL)');
}

// The country list, countries.bin, is made small for a host with little room:
// the free list in SQLite takes tens of megabytes, this about three.
//
//   "DOVYGEO1", the day it was loaded (10 bytes), the number of countries (2
//   bytes) and their two-letter codes; then for IPv4 and for IPv6:
//   the number of groups and of ranges (4 bytes each), the groups, the ranges.
//
// A range is where a country's addresses begin (they go on to the next range):
// 2 bytes and the number of the country (1 byte). The bytes before those are the
// group's: the first 2 of an IPv4 address, the first 4 of an IPv6 one, of which
// only 6 are kept. A group is its bytes and the number of its first range.
const GEO_FAMILIES = [4 => 2, 16 => 4];

/** Of $count records from $at, the last whose first bytes are at most $key, or -1. */
function geoSearch($file, int $at, int $size, int $from, int $to, string $key): int {
    $found = -1;
    while ($from < $to) {
        $middle = intdiv($from + $to, 2);
        fseek($file, $at + $middle * $size);
        if (strcmp((string)fread($file, strlen($key)), $key) <= 0) {
            $found = $middle;
            $from = $middle + 1;
        } else {
            $to = $middle;
        }
    }
    return $found;
}

/** The two-letter country of an address, or '' when the list does not know it. */
function countryOf(string $address): string {
    $packed = @inet_pton($address);
    if ($packed === false) return '';
    // An IPv4 address written as IPv6 (::ffff:a.b.c.d) is looked up as IPv4.
    if (strlen($packed) === 16 && str_starts_with($packed, str_repeat("\0", 10) . "\xff\xff")) {
        $packed = substr($packed, 12);
    }
    try {
        $file = @fopen(statsDir() . '/countries.bin', 'rb');
        if (!$file || fread($file, 8) !== 'DOVYGEO1') return '';
        fseek($file, 18);
        $names = unpack('n', fread($file, 2))[1];
        $codes = fread($file, 2 * $names);
        foreach (GEO_FAMILIES as $length => $head) {
            [, $groups, $ranges] = unpack('N2', fread($file, 8));
            $at = ftell($file);
            $rangesAt = $at + $groups * ($head + 4);
            if ($length !== strlen($packed)) {
                fseek($file, $rangesAt + $ranges * 3);
                continue;
            }
            $group = geoSearch($file, $at, $head + 4, 0, $groups, substr($packed, 0, $head));
            if ($group < 0) return '';
            fseek($file, $at + $group * ($head + 4));
            $prefix = fread($file, $head);
            $first = unpack('N', fread($file, 4))[1];
            if ($group + 1 < $groups) fseek($file, $head, SEEK_CUR);
            $end = $group + 1 < $groups ? unpack('N', fread($file, 4))[1] : $ranges;
            $range = $prefix === substr($packed, 0, $head)
                ? geoSearch($file, $rangesAt, 3, $first, $end, substr($packed, $head, 2)) : $end - 1;
            if ($range < 0) $range = $first - 1;   // the range began in the group before
            if ($range < 0) return '';
            fseek($file, $rangesAt + $range * 3 + 2);
            $country = substr($codes, 2 * ord(fread($file, 1)), 2);
            return $country === 'ZZ' ? '' : $country;
        }
    } catch (Throwable) {
    }
    return '';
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

function isRobot(string $agent): bool {
    return (bool)preg_match('/bot\b|crawl|spider|slurp|preview|monitor|scan/i', $agent);
}

/** Adds one to the counter of this video. Never throws. */
function recordPlay(string $name, string $agent, string $address): void {
    try {
        if (isRobot($agent)) return;
        statsDb()->prepare('INSERT INTO video VALUES (?,?,?,1) ON CONFLICT(day, name, country) DO UPDATE SET n=n+1')
            ->execute([gmdate('Y-m-d'), $name, countryOf($address)]);
    } catch (Throwable $failure) {
        error_log('Dovy videos: ' . get_class($failure));
    }
}

/** Plays since $since (a Y-m-d day, or '' for all): by video (0 included), by country (as codes) and by day. */
function playTotals(string $since): array {
    $q = statsDb()->prepare('SELECT day, name, country, n FROM video WHERE day>=? ORDER BY day');
    $q->execute([$since]);
    $byVideo = array_fill_keys(array_values(DOVY_VIDEOS), 0);
    $byCountry = $byDay = [];
    foreach ($q as $row) {
        $label = DOVY_VIDEOS[$row['name']] ?? $row['name'];
        $byVideo[$label] = ($byVideo[$label] ?? 0) + (int)$row['n'];
        $byCountry[$row['country']] = ($byCountry[$row['country']] ?? 0) + (int)$row['n'];
        $byDay[$row['day']] = ($byDay[$row['day']] ?? 0) + (int)$row['n'];
    }
    arsort($byVideo);
    arsort($byCountry);
    return [$byVideo, $byCountry, $byDay];
}

/** The first 25 of these countries, by name instead of code. */
function namedCountries(array $totals): array {
    $named = [];
    foreach ($totals as $code => $total) $named[countryName((string)$code)] = $total;
    return array_slice($named, 0, 25, true);
}

/** The first day with a counted play, or ''. */
function playsBegan(): string {
    return (string)statsDb()->query('SELECT min(day) FROM video')->fetchColumn();
}

/** Adds one to the counter of this download. Never throws: a download must not fail because of statistics. */
function recordDownload(string $asset, string $version, string $source, string $agent, string $address): void {
    try {
        if (isRobot($agent)) return;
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
 * Replaces the country list with this month's DB-IP Lite country list
 * (https://db-ip.com, CC BY 4.0: the admin page credits it). Returns the
 * number of ranges read. $from names a local .csv or .csv.gz, for tests.
 */
function loadCountries(?string $from = null): int {
    @set_time_limit(300);
    $file = $from;
    if ($file === null) {
        // In the system's own temporary folder: the site's host has little room left.
        $file = tempnam(sys_get_temp_dir(), 'dovy');
        if ($file === false) throw new RuntimeException('Cannot write the country list');
        $got = false;
        foreach ([time(), strtotime('first day of last month')] as $when) {
            $got = httpGet('https://download.db-ip.com/free/dbip-country-lite-' . gmdate('Y-m', $when) . '.csv.gz', $file, 120);
            clearstatcache();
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
    $codes = ['ZZ' => 0];
    $made = [];
    foreach (GEO_FAMILIES as $length => $head) {
        $made[$length] = ['groups' => '', 'ranges' => '', 'group' => null, 'country' => -1, 'at' => ''];
    }
    $count = 0;
    while (($row = fgetcsv($in, 200, ',', '"', '')) !== false) {
        if (count($row) < 3 || !preg_match('/^[A-Z]{2}$/', $row[2])) continue;
        $first = @inet_pton($row[0]);
        if ($first === false) continue;
        $count++;
        $country = $codes[$row[2]] ??= count($codes);
        $length = strlen($first);
        $head = GEO_FAMILIES[$length];
        $family = &$made[$length];
        $at = substr($first, 0, $head + 2);
        if ($country === $family['country']) continue;   // the same country goes on
        if ($at === $family['at']) {
            // Finer than what is kept: the last one there is the one that goes on.
            $family['ranges'][-1] = chr($country);
            $family['country'] = $country;
            continue;
        }
        if (strcmp($at, $family['at']) < 0 || $country > 255) throw new RuntimeException('The country list is not as expected');
        $group = substr($at, 0, $head);
        if ($group !== $family['group']) {
            $family['groups'] .= $group . pack('N', intdiv(strlen($family['ranges']), 3));
            $family['group'] = $group;
        }
        $family['ranges'] .= substr($at, $head) . chr($country);
        $family['country'] = $country;
        $family['at'] = $at;
        unset($family);
    }
    unset($family);
    gzclose($in);
    if ($from === null) @unlink($file);
    if ($count < ($from === null ? 100000 : 1)) throw new RuntimeException('The country list is incomplete');
    $out = 'DOVYGEO1' . gmdate('Y-m-d') . pack('n', count($codes)) . implode('', array_keys($codes));
    foreach (GEO_FAMILIES as $length => $head) {
        $out .= pack('N2', intdiv(strlen($made[$length]['groups']), $head + 4), intdiv(strlen($made[$length]['ranges']), 3))
            . $made[$length]['groups'] . $made[$length]['ranges'];
    }
    $list = statsDir() . '/countries.bin';
    umask(0077);
    if (@file_put_contents($list . '.new', $out) !== strlen($out) || !rename($list . '.new', $list)) {
        @unlink($list . '.new');
        throw new RuntimeException('No room for the country list');
    }
    @unlink(statsDir() . '/geo.sqlite');   // where the list was kept before
    return $count;
}

/** [day loaded or '', size in bytes] of the country list. */
function countriesState(): array {
    $list = statsDir() . '/countries.bin';
    if (!is_file($list)) return ['', 0];
    $start = (string)file_get_contents($list, false, null, 0, 18);
    return str_starts_with($start, 'DOVYGEO1') ? [substr($start, 8), (int)filesize($list)] : ['', 0];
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
function barChart(array $bars, string $title, string $none = 'No downloads counted in this period.'): string {
    $esc = fn(string $s): string => htmlspecialchars($s, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8');
    if (!$bars) return '<p>' . $esc($none) . '</p>';
    $max = max(1, max($bars));
    $sum = array_sum($bars);
    $row = 26;
    $height = count($bars) * $row + 6;
    $svg = '<svg class="dl-chart" role="img" aria-label="' . $esc($title) . '" viewBox="0 0 720 ' . $height
        . '" width="100%" font-size="13" fill="currentColor">';
    $y = 4;
    foreach ($bars as $label => $count) {
        $width = $count === 0 ? 0 : max(2, (int)round(380 * $count / $max));
        $share = $sum > 0 ? round(100 * $count / $sum) : 0;
        $svg .= '<text x="212" y="' . ($y + 15) . '" text-anchor="end">' . $esc(mb_strimwidth((string)$label, 0, 30, '…')) . '</text>'
            . '<rect x="222" y="' . ($y + 2) . '" width="' . $width . '" height="18" rx="3" fill="#2f7de1"/>'
            . '<text x="' . (230 + $width) . '" y="' . ($y + 15) . '">' . number_format($count) . ' (' . $share . '%)</text>';
        $y += $row;
    }
    return $svg . '</svg>';
}
