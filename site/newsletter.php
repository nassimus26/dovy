<?php
declare(strict_types=1);
require_once __DIR__.'/site-mail.php';
require_once __DIR__.'/download-stats.php';
// Keep the database outside the site mirrored by deploy.sh.
ini_set('display_errors', '0');
header("Content-Security-Policy: default-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'");
header('Referrer-Policy: no-referrer');
header('X-Robots-Tag: noindex');
session_name('dovy_news');
session_start(['cookie_secure' => PHP_SAPI !== 'cli-server', 'cookie_httponly' => true,
    'cookie_samesite' => 'Lax', 'use_strict_mode' => true, 'use_only_cookies' => true]);
header('Cache-Control: no-store');
$_SESSION['csrf'] ??= bin2hex(random_bytes(32));

const ACTIONS = ['join' => 'Confirm subscription', 'leave' => 'Confirm unsubscription', 'admin' => 'Sign in'];

function e(string $s): string {
    return htmlspecialchars($s, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8');
}

function db(): PDO {
    static $db;
    if (!$db) {
        umask(0077);
        $dir = dirname(__DIR__) . '/.dovy-newsletter';
        if (!is_dir($dir) && !mkdir($dir, 0700) && !is_dir($dir)) {
            throw new RuntimeException('Cannot initialize storage');
        }
        $db = new PDO("sqlite:$dir/news.sqlite", null, null, [
            PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION, PDO::ATTR_TIMEOUT => 5,
            PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC]);
        $db->exec('CREATE TABLE IF NOT EXISTS subscriber(email TEXT PRIMARY KEY, confirmed INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS invitation(hash TEXT PRIMARY KEY, email TEXT NOT NULL, purpose TEXT NOT NULL, expires INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS attempt(bucket TEXT NOT NULL, at INTEGER NOT NULL);
            CREATE INDEX IF NOT EXISTS attempts ON attempt(bucket, at)');
    }
    return $db;
}

function query(string $sql, array $args = []): PDOStatement {
    $q = db()->prepare($sql);
    $q->execute($args);
    return $q;
}

function redirect(string $message, string $path = ''): never {
    $_SESSION['notice'] = $message;
    $target = defined('DOVY_PASSWORD_LOGIN') || $path === '?admin'
        ? '/DvAdmin/' : (defined('NEWSLETTER_ADMIN_PAGE') ? '/newsletter-admin.php' : '/newsletter.php' . $path);
    header('Location: ' . $target, true, 303);
    exit;
}

function limited(string $bucket, int $max): bool {
    $key = hash('sha256', $bucket);
    query('INSERT INTO attempt VALUES (?,?)', [$key,time()]);
    return query('SELECT COUNT(*) FROM attempt WHERE bucket=? AND at>?', [$key,time()-3600])->fetchColumn() > $max;
}

function invite(string $purpose, string $email): void {
    if (!filter_var($email, FILTER_VALIDATE_EMAIL) || strlen($email)>254) {
        redirect('Enter a valid email address.', $purpose === 'leave' ? '?unsubscribe' : '');
    }
    query('DELETE FROM invitation WHERE expires<=?', [time()]);
    query('DELETE FROM attempt WHERE at<=?', [time()-3600]);
    $admin = $purpose === 'admin';
    $scope = $admin ? 'admin' : 'reader';
    if (limited($scope . ':ip:' . $_SERVER['REMOTE_ADDR'], 12) || limited($scope . ':address:' . $email, 4)) {
        redirect('Too many requests. Please try again in an hour.');
    }
    $key = bin2hex(random_bytes(32));
    $hash = hash('sha256', $key);
    $minutes = $admin ? 15 : 1440;
    query('INSERT INTO invitation VALUES (?,?,?,?)', [$hash,$email,$purpose,time()+60*$minutes]);
    $subject = 'Dovy newsletter - ' . ACTIONS[$purpose];
    $duration = $admin ? '15 minutes' : '24 hours';
    $page = $admin ? 'newsletter-admin.php' : 'newsletter.php';
    $body = "$subject\n\nhttps://dovy.cc/$page?key=$key\n\nThis link works once for $duration. If you did not request it, ignore this email.";
    if (!siteMail($email, $subject, $body)) {
        query('DELETE FROM invitation WHERE hash=?', [$hash]);
        redirect('Unable to send email. Please try again later.');
    }
    redirect($admin ? 'A sign-in link has been sent to the site owner.' : 'Check your email and follow the link to confirm your request.');
}

function confirm(string $hash): never {
    // A mail scanner opening the URL cannot consume a link. Serialize competing confirmations.
    db()->exec('BEGIN IMMEDIATE');
    $row = query('SELECT * FROM invitation WHERE hash=? AND expires>?', [$hash,time()])->fetch();
    if (!$row) {
        db()->exec('ROLLBACK');
        redirect('This link is invalid or has expired.');
    }
    $purpose = $row['purpose'];
    $email = $row['email'];
    $scope = $purpose === 'admin' ? "purpose='admin'" : "purpose<>'admin'";
    query("DELETE FROM invitation WHERE email=? AND $scope", [$email]);
    if ($purpose === 'join') {
        query('INSERT OR IGNORE INTO subscriber VALUES (?,?)', [$email,time()]);
    } elseif ($purpose === 'leave') {
        query('DELETE FROM subscriber WHERE email=?', [$email]);
    }
    db()->exec('COMMIT');
    if ($purpose === 'admin' && $email === OWNER) {
        session_regenerate_id(true);
        $_SESSION['owner'] = OWNER;
        $_SESSION['expires'] = time()+1800;
        $_SESSION['csrf'] = bin2hex(random_bytes(32));
        redirect('', '?admin');
    }
    if ($purpose === 'admin') redirect('Request a new sign-in link.', '?admin');
    redirect($purpose === 'join' ? 'You’re subscribed to the Dovy newsletter.' : 'You’re unsubscribed from the Dovy newsletter.');
}

$passwordPage = defined('DOVY_PASSWORD_LOGIN');
$admin = $passwordPage || defined('NEWSLETTER_ADMIN_PAGE') || isset($_GET['admin']);
$leave = isset($_GET['unsubscribe']);
$purpose = $admin ? 'admin' : ($leave ? 'leave' : 'join');
$key = $passwordPage ? null : ($_GET['key'] ?? null);
$hash = is_string($key) ? hash('sha256', $key) : '';
$notice = $_SESSION['notice'] ?? '';
unset($_SESSION['notice']);
$signedIn = $admin && ($_SESSION['owner'] ?? null) === OWNER && ($_SESSION['expires'] ?? 0) > time();
try {
    if ($_SERVER['REQUEST_METHOD'] === 'POST') {
        // The static homepage only requests an email. All state changes require a session token.
        if (($_SERVER['HTTP_SEC_FETCH_SITE'] ?? '') === 'cross-site' ||
            (($admin || $key !== null || $leave) && ($_POST['csrf'] ?? '') !== $_SESSION['csrf'])) {
            http_response_code(403);
            exit('Please reload the form and try again.');
        }
        if ($key !== null) confirm($hash);
        if ($signedIn && isset($_POST['countries'])) {
            // Fetch this month's country list, so that downloads can be counted per country.
            try {
                $_SESSION['notice'] = number_format(loadCountries()) . ' address ranges loaded.';
            } catch (Throwable $failure) {
                error_log('Dovy downloads: ' . $failure->getMessage());
                $_SESSION['notice'] = 'The country list could not be loaded. Try again later.';
            }
            header('Location: /DvAdmin/?downloads', true, 303);
            exit;
        }
        if ($signedIn) {
            session_destroy();
            header('Location: /DvAdmin/', true, 303);
            exit;
        }
        if ($passwordPage) {
            query('DELETE FROM attempt WHERE at<=?', [time()-3600]);
            if (limited('password:ip:' . $_SERVER['REMOTE_ADDR'], 10)) {
                redirect('Too many attempts. Try again in an hour.');
            }
            $hashFile = dirname(__DIR__) . '/.dovy-newsletter/admin.hash';
            $stored = trim((string)file_get_contents($hashFile));
            $password = $_POST['password'] ?? null;
            if ($stored === '' || !is_string($password) || strlen($password) > 72 ||
                !password_verify($password, $stored) || ($_POST['username'] ?? '') !== 'DvAdmin') {
                redirect('Incorrect username or password.');
            }
            session_regenerate_id(true);
            $_SESSION = ['owner'=>OWNER, 'expires'=>time()+1800, 'csrf'=>bin2hex(random_bytes(32))];
            redirect('');
        }
        $email = is_string($_POST['email'] ?? null) ? strtolower(trim($_POST['email'])) : '';
        invite($purpose, $admin ? OWNER : $email);
    }
    if ($key !== null) {
        $action = query('SELECT purpose FROM invitation WHERE hash=? AND expires>?', [$hash,time()])->fetchColumn();
    } elseif ($signedIn && isset($_GET['downloads'])) {
        $days = (int)($_GET['days'] ?? 30);
        if (!in_array($days, [7, 30, 90, 365, 0], true)) $days = 30;
        $since = $days === 0 ? '' : gmdate('Y-m-d', time() - 86400 * ($days - 1));
        $stats = [];
        foreach (['day', 'os', 'country', 'asset', 'version', 'arch', 'source'] as $column) {
            $stats[$column] = downloadTotals($column, $since);
        }
        $stats['country'] = namedCountries($stats['country']);
        $named = fn(array $totals, array $names): array => array_combine(
            array_map(fn($k) => $names[$k] ?? ($k === '' ? 'Unknown' : $k), array_keys($totals)), $totals);
        $stats['os'] = $named($stats['os'], ['linux'=>'Linux', 'macos'=>'macOS', 'windows'=>'Windows', 'android'=>'Android', 'ios'=>'iOS']);
        $stats['arch'] = $named($stats['arch'], ['x64'=>'x64 (Intel, AMD)', 'arm64'=>'Arm64']);
        $stats['source'] = $named($stats['source'], ['installer'=>'Install script', 'site'=>'Link on dovy.cc']);
        $total = array_sum($stats['day']);
        [$plays, $playCountries, $playDays] = playTotals($since);
        $playsBegan = playsBegan();
        [$geoLoaded, $geoSize] = countriesState();
        $github = githubCounts();
    } elseif ($signedIn) {
        $find = is_string($_GET['find'] ?? null) ? substr(trim($_GET['find']),0,254) : '';
        $where = 'WHERE instr(email, lower(?)) > 0';
        $count = (int)query("SELECT count(*) FROM subscriber $where", [$find])->fetchColumn();
        $last = max(1, (int)ceil($count/50));
        $page = max(1,min($last,(int)($_GET['page'] ?? 1)));
        $offset = ($page-1)*50;
        $rows = query("SELECT * FROM subscriber $where ORDER BY confirmed DESC,email LIMIT 50 OFFSET $offset", [$find])->fetchAll();
    }
} catch (Throwable $failure) {
    error_log('Dovy newsletter: ' . get_class($failure));
    http_response_code(503);
    exit('The newsletter is temporarily unavailable. Please try again later.');
}
?>
<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title><?= $admin ? 'Newsletter admin | Dovy' : 'Dovy newsletter' ?></title><link rel="stylesheet" href="/style.css?v=20261226tabs"></head>
<body><main class="wrap news-page">
<a href="/index.html">← Dovy</a>
<h1><?= $signedIn ? (isset($stats) ? 'Dovy admin' : 'Newsletter subscribers') : ($admin ? 'Newsletter admin' : 'Dovy newsletter') ?></h1>
<?php if ($notice !== ''): ?><p role="status"><?= e($notice) ?></p><?php endif ?>
<?php if ($key !== null && !$action): ?>
<p>This link is invalid or has expired. Request a new link.</p>
<?php else: ?>
<?php if ($signedIn && $key === null && isset($stats)): ?>
<p><a class="btn" href="/DvAdmin/">Newsletter subscribers</a> <a class="btn" href="/community/?admin">Forum administration</a></p>
<p>Period: <?php foreach ([7=>'7 days', 30=>'30 days', 90=>'90 days', 365=>'1 year', 0=>'All'] as $d => $label): ?>
<?php if ($d === $days): ?><strong><?= $label ?></strong><?php else: ?><a href="/DvAdmin/?downloads&amp;days=<?= $d ?>"><?= $label ?></a><?php endif ?> ·
<?php endforeach ?> days in UTC.</p>
<h2>Video plays</h2>
<p><?= number_format(array_sum($plays)) ?> plays on dovy.cc<?= $playsBegan === '' ? '. None has been counted yet' : ', counted since ' . e($playsBegan) ?>.
A play is counted once per visit to a page, when the video starts. No address is stored, and plays on YouTube or elsewhere are not included.</p>
<h3>By video</h3>
<?= barChart($plays, 'Plays by video') ?>
<h3>By country (first 25)</h3>
<?= barChart(namedCountries($playCountries), 'Plays by country', 'No plays counted in this period.') ?>
<h3>By day</h3>
<?= barChart($playDays, 'Plays by day', 'No plays counted in this period.') ?>
<h2>Downloads</h2>
<p><?= number_format($total) ?> downloads counted through dovy.cc<?= $days ? '' : ' since counting began' ?>.</p>
<?php foreach (['os'=>'By operating system', 'country'=>'By country (first 25)', 'day'=>'By day', 'asset'=>'By file',
    'version'=>'By version asked for', 'arch'=>'By processor', 'source'=>'By source'] as $column => $heading): ?>
<h3><?= $heading ?></h3>
<?= barChart($stats[$column], $heading) ?>
<?php endforeach ?>
<h3>Countries</h3>
<?php if ($geoSize > 0): ?>
<p>Country list loaded on <?= e($geoLoaded) ?> (<?= number_format($geoSize / 1048576, 1) ?> MB). Addresses move between countries, so load it again every month or two.
<a href="https://db-ip.com" rel="noopener">IP Geolocation by DB-IP</a>.</p>
<?php else: ?>
<p><strong>No country list is loaded yet, so every download and video play is counted as “Unknown”.</strong> Load it once with the button below.
It downloads the free country list of <a href="https://db-ip.com" rel="noopener">DB-IP</a> (about 5 MB, kept as about 3) to this server; no visitor address is sent anywhere.</p>
<?php endif ?>
<form method="post" action="/DvAdmin/?downloads"><input type="hidden" name="csrf" value="<?= e($_SESSION['csrf']) ?>">
<button class="btn" name="countries" value="1"><?= $geoSize > 0 ? 'Update the country list' : 'Load the country list' ?></button></form>
<h3>What is counted</h3>
<p>One is added to a counter each time someone follows a download link on dovy.cc or runs the install script. The counter is
per day, file, version, operating system, processor and country: no address and no single download is stored.
Downloads that never touch dovy.cc (Homebrew, apt, dnf, or a link straight to GitHub) are not in the charts above.</p>
<?php if ($github): ?>
<h3>All downloads counted by GitHub</h3>
<p>Every download of a release file, package managers included, since the release was published. GitHub gives no country.</p>
<?php foreach (array_slice($github, 0, 3, true) as $tag => $files): arsort($files); ?>
<h4><?= e((string)$tag) ?>: <?= number_format(array_sum($files)) ?></h4>
<?= barChart(array_slice(array_filter($files), 0, 20, true), 'Downloads of ' . $tag . ' counted by GitHub') ?>
<?php endforeach ?>
<?php endif ?>
<?php elseif ($signedIn && $key === null): ?>
<p><a class="btn" href="/DvAdmin/?downloads">Video plays and downloads</a> <a class="btn" href="/community/?admin">Forum administration</a></p>
<form class="news-row" method="get"><input type="hidden" name="admin" value="1">
<input type="search" aria-label="Find email" name="find" placeholder="Find email" value="<?= e($find) ?>"><button class="btn">Search</button></form>
<p><?= $count ?> confirmed <?= $find === '' ? 'subscribers' : 'matches' ?></p>
<table><thead><tr><th>Email</th><th>Confirmed (UTC)</th></tr></thead><tbody>
<?php foreach ($rows as $row): ?><tr><td><?= e($row['email']) ?></td><td><?= gmdate('Y-m-d H:i', $row['confirmed']) ?></td></tr><?php endforeach ?>
</tbody></table>
<?php if ($page>1): ?><a href="?admin&amp;find=<?= rawurlencode($find) ?>&amp;page=<?= $page-1 ?>">Previous</a><?php endif ?>
<?php if ($page<$last): ?><a href="?admin&amp;find=<?= rawurlencode($find) ?>&amp;page=<?= $page+1 ?>">Next</a><?php endif ?>
<?php endif ?>
<form method="post"<?= $passwordPage ? ' action="/DvAdmin/"' : ($admin && $key === null ? ' action="/newsletter-admin.php"' : '') ?>>
<input type="hidden" name="csrf" value="<?= e($_SESSION['csrf']) ?>">
<?php if ($key !== null): ?><button class="btn primary"><?= e(ACTIONS[$action]) ?></button>
<?php elseif ($passwordPage && !$signedIn): ?>
<label for="username">Username</label>
<div class="news-row"><input id="username" name="username" autocomplete="username" required></div>
<label for="password">Password</label>
<div class="news-row"><input id="password" type="password" name="password" autocomplete="current-password" required></div>
<button class="btn primary" type="submit">Sign in</button>
<?php elseif ($admin): ?><button class="btn"><?= $signedIn ? 'Sign out' : 'Email me a sign-in link' ?></button>
<?php else: ?>
<label for="email">Email address</label>
<div class="news-row"><input id="email" name="email" type="email" autocomplete="email" required maxlength="254">
<button class="btn primary"><?= $leave ? 'Unsubscribe' : 'Subscribe' ?></button></div>
<small>We’ll send a confirmation link. We keep your address and confirmation date until you unsubscribe.</small>
<?php endif ?>
</form>
<?php endif ?>
<?php if ($admin): ?>
<?php if (!$passwordPage && !$signedIn && $key === null): ?><p>Only the site owner can view subscribers. Open the email titled “Dovy newsletter - Sign in” within 15 minutes, then select Sign in.</p><?php endif ?>
<?php else: ?>
<p><a href="newsletter.html">Subscribe</a> · <a href="newsletter.php?unsubscribe">Unsubscribe</a> · <a href="/DvAdmin/">Newsletter admin</a></p>
<?php endif ?>
</main></body></html>
