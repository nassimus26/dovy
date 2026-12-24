<?php
declare(strict_types=1);
if (function_exists('opcache_invalidate')) @opcache_invalidate(__FILE__, true);
require_once __DIR__.'/site-mail.php';
require_once __DIR__.'/community-url.php';
// Separate from newsletter consent and storage. Public reads, verified writes.
ini_set('display_errors', '0');
header("Content-Security-Policy: default-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'");
header('Referrer-Policy: no-referrer');
header('Cache-Control: no-store');
header('X-Content-Type-Options: nosniff');
$options=['cookie_secure'=>PHP_SAPI !== 'cli-server', 'cookie_httponly'=>true,
    'cookie_samesite'=>'Lax', 'use_strict_mode'=>true, 'use_only_cookies'=>true];
// Check site access afresh without copying it into the member's session.
$siteOwner=false;
if (isset($_COOKIE['dovy_news'])) {
    session_name('dovy_news');
    session_start($options+['read_and_close'=>true]);
    $siteOwner=($_SESSION['owner'] ?? null)===OWNER && ($_SESSION['expires'] ?? 0)>time();
    $_SESSION=[];
    session_id($_COOKIE['dovy_forum'] ?? '');
}
session_name('dovy_forum');
session_start($options);
$_SESSION['csrf'] ??= bin2hex(random_bytes(32));
const CATEGORIES = ['start'=>'Getting started','design'=>'Language design','show'=>'Showcase',
    'perf'=>'Performance','db'=>'Dovy DB'];
const REPO = 'https://github.com/nassimus26/dovy/blob/main/';
const GUIDES = [
    'start'=>[
        ['Installing Dovy','/docs/01-getting-started.html','Which installation step would benefit from an example for your platform?'],
        ['The Dovy command','/docs/06-the-dovy-command.html','Which command gave you an unexpected diagnostic?'],
        ['Testing','/docs/14-testing.html','How do you isolate time-dependent behavior in a Dovy test?']],
    'design'=>[
        ['Memory model','/docs/02-memory-model.html','Where does the distinction between values and class references matter in your code?'],
        ['Collections','/docs/04-collections.html','When would you choose a snapshot over a shared collection?'],
        ['Design decisions',REPO.'spec/decisions.md','Which documented language decision would you revisit, and what example motivates the change?']],
    'show'=>[
        ['Producer and consumer','/docs/21-producer-consumer.html','What have you connected with Dovy channels?'],
        ['Web services','/docs/10-web-services.html','Can you share a small endpoint you built in Dovy?'],
        ['Interoperability','/docs/15-interoperability.html','Which library have you called from Dovy?']],
    'perf'=>[
        ['Optimizer reports','/docs/18-performance.html','What did the --explain report reveal about your hot loop?'],
        ['Benchmark inputs',REPO.'bench/manifest.toml','Which input size best represents your workload?'],
        ['Benchmark history',REPO.'bench/results/HISTORY.md','Can you reproduce a reported result on your hardware?']],
    'db'=>[
        ['Live queries',REPO.'db/docs/reactive.md','Which changes should a live query deliver in your application?'],
        ['Transactions',REPO.'db/docs/transactions.md','How do you test rollback and savepoints?'],
        ['Backup and restore',REPO.'db/docs/backup-and-restore.md','How do you verify a restored Dovy DB database?']]
];

function esc(string $s): string { return htmlspecialchars($s, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8'); }
function field(array $data,string $key): string {
    return is_string($data[$key] ?? null) ? trim($data[$key]) : '';
}
function go(string $path='',string $notice=''): never {
    $_SESSION['notice']=$notice;
    if ($path==='') $path='/community/';
    if (str_starts_with($path,'?')) $path='/community/'.$path;
    header('Location: '.$path,true,303);
    exit;
}
function sql(string $statement,array $args=[]): PDOStatement {
    global $db;
    $q=$db->prepare($statement);
    $q->execute($args);
    return $q;
}
function form(string $action,int $id=0): void {
    echo '<form method="post" action="/community/"><input type="hidden" name="csrf" value="'.$_SESSION['csrf'].'">
    <input type="hidden" name="action" value="'.$action.'"><input type="hidden" name="id" value="'.$id.'">';
}
function button(string $action,int $id,string $label): void {
    form($action,$id);
    echo '<button>'.esc($label).'</button></form>';
}
function limitAttempts(string $key,int $max): void {
    global $db;
    $db->exec('BEGIN IMMEDIATE');
    $hash=hash('sha256',$key);
    sql('DELETE FROM attempts WHERE at<=?',[time()-3600]);
    $count=sql('SELECT count(*) FROM attempts WHERE bucket=?',[$hash])->fetchColumn();
    if ($count<$max) sql('INSERT INTO attempts VALUES (?,?)',[$hash,time()]);
    $db->exec('COMMIT');
    if ($count >= $max) go('', 'Too many requests. Try again in an hour.');
}
set_exception_handler(function(Throwable $error) {
    http_response_code(503);
    exit('The Dovy forum is temporarily unavailable. Please try again later.');
});
umask(0077);
$localData = __DIR__ . '/data/forum.sqlite';
$localCommunity = __DIR__ . '/.dovy-community/forum.sqlite';
$parentDir = dirname(__DIR__) . '/.dovy-community';
$parentFile = $parentDir . '/forum.sqlite';

$dbFile = $parentFile;
if (is_file($localCommunity)) {
    try {
        $cDb = new PDO('sqlite:'.$localCommunity, null, null, [PDO::ATTR_TIMEOUT=>2]);
        if ((int)$cDb->query("SELECT count(*) FROM post WHERE title LIKE 'Does Dovy support reflection%'")->fetchColumn() > 0) {
            $dbFile = $localCommunity;
        }
        unset($cDb);
    } catch (Throwable $e) {}
}

if ($dbFile === $parentFile && is_file($localData)) {
    $needsCopy = !is_file($parentFile);
    if (!$needsCopy) {
        try {
            $checkDb = new PDO('sqlite:'.$parentFile, null, null, [PDO::ATTR_TIMEOUT=>2]);
            if ((int)$checkDb->query("SELECT count(*) FROM post WHERE title LIKE 'Does Dovy support reflection%'")->fetchColumn() === 0) {
                $needsCopy = true;
            }
            unset($checkDb);
        } catch (Throwable $e) {
            $needsCopy = true;
        }
    }
    if ($needsCopy) {
        @unlink($parentFile);
        @unlink($parentFile.'-wal');
        @unlink($parentFile.'-shm');
        if (!@copy($localData, $parentFile)) {
            $webDir = __DIR__ . '/.dovy-community';
            if (!is_dir($webDir)) @mkdir($webDir, 0700, true);
            $dbFile = $webDir . '/forum.sqlite';
            @unlink($dbFile);
            @copy($localData, $dbFile);
        }
    }
}

$dir = dirname($dbFile);
if (!is_dir($dir) && !@mkdir($dir, 0700, true) && !is_dir($dir)) {
    $dir = __DIR__ . '/.dovy-community';
    if (!is_dir($dir)) @mkdir($dir, 0700, true);
    $dbFile = $dir . '/forum.sqlite';
}

$db = new PDO("sqlite:$dbFile", null, null, [
    PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
    PDO::ATTR_TIMEOUT => 5,
    PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC
]);
$db->exec('PRAGMA foreign_keys=ON;
    CREATE TABLE IF NOT EXISTS member(id INTEGER PRIMARY KEY,email TEXT UNIQUE,handle TEXT UNIQUE COLLATE NOCASE);
    CREATE TABLE IF NOT EXISTS forum_admin(member INTEGER PRIMARY KEY REFERENCES member(id) ON DELETE CASCADE);
    CREATE TABLE IF NOT EXISTS login(hash TEXT PRIMARY KEY,email TEXT,expires INTEGER);
    CREATE TABLE IF NOT EXISTS attempts(bucket TEXT,at INTEGER);
    CREATE INDEX IF NOT EXISTS rate ON attempts(bucket,at);
    CREATE TABLE IF NOT EXISTS post(id INTEGER PRIMARY KEY AUTOINCREMENT,author INTEGER REFERENCES member,
        parent INTEGER REFERENCES post ON DELETE CASCADE,category TEXT,title TEXT,body TEXT,created INTEGER);
    CREATE INDEX IF NOT EXISTS replies ON post(parent,id);
    CREATE TABLE IF NOT EXISTS manual_only(member INTEGER PRIMARY KEY REFERENCES member ON DELETE CASCADE);
    CREATE TABLE IF NOT EXISTS subscription(topic INTEGER REFERENCES post ON DELETE CASCADE,
        member INTEGER REFERENCES member ON DELETE CASCADE, enabled INTEGER NOT NULL,
        PRIMARY KEY(topic,member));
    CREATE TABLE IF NOT EXISTS pending_mail(topic INTEGER,member INTEGER,
        reply INTEGER REFERENCES post ON DELETE CASCADE,PRIMARY KEY(topic,member),
        FOREIGN KEY(topic,member) REFERENCES subscription(topic,member) ON DELETE CASCADE);
    CREATE TRIGGER IF NOT EXISTS cancel_mail AFTER UPDATE OF enabled ON subscription WHEN NEW.enabled=0
        BEGIN DELETE FROM pending_mail WHERE topic=NEW.topic AND member=NEW.member; END;
    CREATE INDEX IF NOT EXISTS by_member ON subscription(member,enabled,topic);
    CREATE TABLE IF NOT EXISTS mark(member INTEGER REFERENCES member,post INTEGER REFERENCES post ON DELETE CASCADE,
        kind TEXT,PRIMARY KEY(member,post,kind));
    CREATE INDEX IF NOT EXISTS tally ON mark(post,kind)');

$hasReflectionTopic = (int)$db->query("SELECT count(*) FROM post WHERE title LIKE 'Does Dovy support reflection%'")->fetchColumn();
if ($hasReflectionTopic === 0) {
    $db->exec("DELETE FROM pending_mail; DELETE FROM subscription; DELETE FROM mark; DELETE FROM post; DELETE FROM forum_admin; DELETE FROM member;");
    $members = [
        ['admin@dovy.cc', 'Admin'],
        ['alex@example.org', 'Alex_Dev'],
        ['sarah@example.org', 'Sarah_C'],
        ['kaelen@example.org', 'Kaelen'],
        ['elena@example.org', 'Elena_M'],
    ];
    $memberIds = [];
    $stmt = $db->prepare("INSERT OR IGNORE INTO member(email, handle) VALUES (?, ?)");
    $idStmt = $db->prepare("SELECT id FROM member WHERE email = ?");
    foreach ($members as [$email, $handle]) {
        $stmt->execute([$email, $handle]);
        $idStmt->execute([$email]);
        $memberIds[$handle] = (int)$idStmt->fetchColumn();
    }
    $db->prepare("INSERT OR IGNORE INTO forum_admin(member) VALUES (?)")->execute([$memberIds['Admin']]);
    $now = time() - 86400 * 2;
    $topics = [
        [
            'category' => 'design',
            'author' => 'Alex_Dev',
            'title' => 'Does Dovy support reflection like Java?',
            'body' => "I am coming from Java where runtime reflection is heavily used for frameworks and annotations. Does Dovy support runtime reflection, or does it handle type introspection differently?",
            'reply' => "Dovy favors compile-time reflection (`comptime`) and code generation over heavy runtime reflection to ensure maximum performance and zero-overhead type safety. You can inspect annotations and type metadata at compile time. Read more in [Annotations and compile-time evaluation](../spec/13-annotations-and-comptime.html) and the [Language guide](../docs/08-language-guide.html)."
        ],
        [
            'category' => 'design',
            'author' => 'Sarah_C',
            'title' => 'When should I use value records vs class or shared class?',
            'body' => "I'm coming from languages with classes everywhere. In Dovy, what's the core rule of thumb for choosing between `value` records and classes?",
            'reply' => "Great question, Sarah. `value` types are inline, immutable-by-default, copied on assignment, and managed without reference counting overhead, making them ideal for data models and domain objects. `class` handles reference semantics, while `shared class` allows safe concurrent sharing across fibers. For a deep dive into ownership and memory layout, check out the [Memory model documentation](../docs/02-memory-model.html)."
        ],
        [
            'category' => 'start',
            'author' => 'Kaelen',
            'title' => 'Can I use Claude to code in Dovy?',
            'body' => "I use Anthropic's Claude for AI-assisted coding. Is Claude capable of writing Dovy code, or will it be supported in future releases?",
            'reply' => "Official Dovy support will likely be included in a future release of Claude as Dovy adoption grows. In the meantime, you can provide the Dovy specification or the [AI Essentials Guide](../docs/ai/dovy-essentials.md) directly to Claude to assist with coding and code generation."
        ],
        [
            'category' => 'show',
            'author' => 'Elena_M',
            'title' => 'Are there any books for Dovy?',
            'body' => "Are there official or third-party books available for learning Dovy programming from beginner to advanced topics?",
            'reply' => "Yes, official Dovy books should be published soon! In the meantime, you can follow our interactive [Tutorials](../tutorials/index.html) and comprehensive [Documentation](../docs/index.html)."
        ],
    ];
    $topicStmt = $db->prepare("INSERT INTO post(author, parent, category, title, body, created) VALUES (?, NULL, ?, ?, ?, ?)");
    $replyStmt = $db->prepare("INSERT INTO post(author, parent, category, title, body, created) VALUES (?, ?, NULL, '', ?, ?)");
    foreach ($topics as $i => $t) {
        $authorId = $memberIds[$t['author']];
        $created = $now + ($i * 3600 * 6);
        $topicStmt->execute([$authorId, $t['category'], $t['title'], $t['body'], $created]);
        $topicId = (int)$db->lastInsertId();
        $replyCreated = $created + 1800;
        $replyStmt->execute([$memberIds['Admin'], $topicId, $t['reply'], $replyCreated]);
    }
}

if (($_SESSION['until'] ?? 0)<time()) unset($_SESSION['user']);
$uid=$_SESSION['user'] ?? 0;
$me=sql('SELECT * FROM member WHERE id=?',[$uid])->fetch();
$owner=$siteOwner || ($me && $me['email']===OWNER);
$mod=$owner || ($me && sql('SELECT 1 FROM forum_admin WHERE member=?',[$uid])->fetchColumn());
function forbidden(): never {
    http_response_code(403);
    exit('Action unavailable.');
}
if (!$mod && (isset($_GET['admin']) || isset($_GET['reports']))) forbidden();
function autoSubscribe(int $member): bool {
    return !sql('SELECT 1 FROM manual_only WHERE member=?',[$member])->fetchColumn();
}
$cat=field($_GET,'category');
if (!isset(CATEGORIES[$cat])) $cat='';
$notice=$_SESSION['notice'] ?? '';
unset($_SESSION['notice']);
if (isset($_GET['key'])) {
    header('X-Robots-Tag: noindex');
    // Following an email link only opens a confirmation page, even for mail scanners.
    $_SESSION['pending']=hash('sha256',field($_GET,'key'));
    go('?confirm');
}
$pending=sql('SELECT email FROM login WHERE hash=? AND expires>?',[$_SESSION['pending'] ?? '',time()])->fetchColumn();
$existing=$pending && sql('SELECT id FROM member WHERE email=?',[$pending])->fetchColumn();
if ($_SERVER['REQUEST_METHOD']==='POST') {
    if (!hash_equals($_SESSION['csrf'],field($_POST,'csrf'))) {
        http_response_code(403);
        exit('Please reload the forum and try again.');
    }
    $action=field($_POST,'action');
    if ($action==='logout') {
        $_SESSION=[];
        session_destroy();
        header('Location: /community/',true,303);
        exit;
    }
    if ($action==='email') {
        $email=strtolower(field($_POST,'email'));
        if (strlen($email)>254 || !filter_var($email,FILTER_VALIDATE_EMAIL)) go('?join','Enter a valid email address.');
        limitAttempts('ip:'.$_SERVER['REMOTE_ADDR'],12);
        limitAttempts('email:'.$email,4);
        $key=bin2hex(random_bytes(32));
        $hash=hash('sha256',$key);
        sql('DELETE FROM login WHERE expires<=?',[time()]);
        sql('INSERT INTO login VALUES (?,?,?)',[$hash,$email,time()+900]);
        if (!siteMail($email,'Dovy community sign-in',"Continue to the Dovy forum\n\nhttps://dovy.cc/community/?key=$key\n\nThis link works once for 15 minutes. Ignore this email if you did not request it.")) {
            sql('DELETE FROM login WHERE hash=?',[$hash]);
            go('?join','Email could not be sent. Please try again later.');
        }
        go('?join','Check your inbox for a one-time link. It expires in 15 minutes.');
    }
    if ($action==='confirm') {
        if (!hash_equals($_SESSION['pending'] ?? '',field($_POST,'challenge'))) go('?join','Please reopen your sign-in link.');
        if (!$pending) go('?join','This link has expired or was already used.');
        $handle=field($_POST,'handle');
        if (!$existing && (!preg_match('/^[a-zA-Z][a-zA-Z0-9_]{2,23}$/D',$handle) ||
            preg_match('/^(admin|dovy|moderator|staff|official)/i',$handle))) go('?confirm','Choose a different public username.');
        $db->exec('BEGIN IMMEDIATE');
        if (!sql('DELETE FROM login WHERE hash=? AND expires>?',[$_SESSION['pending'],time()])->rowCount()) {
            $db->exec('ROLLBACK');
            go('?join','Request a fresh sign-in link.');
        }
        if (!$existing && !sql('INSERT OR IGNORE INTO member(email,handle) VALUES (?,?)',[$pending,$handle])->rowCount()) {
            $db->exec('ROLLBACK');
            go('?confirm','That username is taken. Please choose another.');
        }
        $user=sql('SELECT id FROM member WHERE email=?',[$pending])->fetchColumn();
        $db->exec('COMMIT');
        session_regenerate_id(true);
        $_SESSION=['user'=>$user,'until'=>time()+86400,'csrf'=>bin2hex(random_bytes(32))];
        go('','Signed in to the Dovy community.');
    }
    $id=(int)field($_POST,'id');
    if ($action==='grant' || $action==='revoke') {
        if (!$owner) forbidden();
        $target=sql('SELECT handle FROM member WHERE id=? AND email<>?',[$id,OWNER])->fetchColumn();
        if (!$target) forbidden();
        $grant=$action==='grant';
        sql($grant?'INSERT OR IGNORE INTO forum_admin(member) VALUES (?)':'DELETE FROM forum_admin WHERE member=?',[$id]);
        go('?admin',($grant?'Granted forum admin rights to @':'Revoked forum admin rights for @').$target.'.');
    }
    if (!$me && !($mod && in_array($action,['delete','dismiss'],true))) go('?join','Sign in to participate.');
    if ($action==='auto_on' || $action==='auto_off') {
        sql($action==='auto_off'?'INSERT OR IGNORE INTO manual_only(member) VALUES (?)':
            'DELETE FROM manual_only WHERE member=?',[$uid]);
        go('?settings','Email preferences saved.');
    }
    $post=sql('SELECT * FROM post WHERE id=?',[$id])->fetch();
    if ($action==='topic' || $action==='reply') {
        $category=field($_POST,'category');
        $title=field($_POST,'title');
        $body=field($_POST,'body');
        $topic=$action==='topic';
        if (!$topic && (!$post || $post['parent']!==null)) go('','Discussion unavailable.');
        if ($body==='' || strlen($body)>16000 || !preg_match('//u',$body) ||
            ($topic && (!isset(CATEGORIES[$category]) || $title==='' || strlen($title)>300 || !preg_match('//u',$title)))) {
            go($topic?'?new':topicUrl($id,$post['title']),'Check the title, category and message length.');
        }
        limitAttempts('post:'.$uid,30);
        $db->exec('BEGIN IMMEDIATE');
        sql('INSERT INTO post(author,parent,category,title,body,created) VALUES (?,?,?,?,?,?)',
            [$uid,$topic?null:$id,$topic?$category:null,$topic?$title:null,$body,time()]);
        $new=(int)$db->lastInsertId();
        $position=$topic ? 0 : (int)sql('SELECT count(*) FROM post WHERE parent=? AND id<?',[$id,$new])->fetchColumn();
        $discussion=$topic?$new:$id;
        // An explicit unsubscribe remains in force even after another reply.
        if (autoSubscribe($uid)) {
            sql('INSERT OR IGNORE INTO subscription(topic,member,enabled) VALUES (?,?,1)',[$discussion,$uid]);
        }
        if (!$topic) {
            sql('INSERT INTO pending_mail(topic,member,reply)
                SELECT topic,member,? FROM subscription WHERE topic=? AND enabled=1 AND member<>?
                ON CONFLICT(topic,member) DO UPDATE SET reply=excluded.reply',[$new,$id,$uid]);
        }
        $db->exec('COMMIT');
        $link=topicUrl($discussion,$topic?$title:$post['title'],1+intdiv($position,30)).'#p'.$new;

        go($link);
    }
    if (!$post) go('','Discussion unavailable.');
    if (($action==='subscribe' || $action==='unsubscribe') && $post['parent']===null) {
        $on=$action==='subscribe';
        sql('INSERT INTO subscription(topic,member,enabled) VALUES (?,?,?)
            ON CONFLICT(topic,member) DO UPDATE SET enabled=excluded.enabled',[$id,$uid,(int)$on]);
        go(field($_POST,'from')==='settings'?'?settings':topicUrl($id,$post['title']),
            $on?'You will receive email for new replies.':'Unsubscribed from this discussion.');
    }
    $back=$post['parent']===null ? topicUrl($id,$post['title']) :
        topicUrl($post['parent'],sql('SELECT title FROM post WHERE id=?',[$post['parent']])->fetchColumn());
    if ($action==='delete' && ($mod || ($post['author']==$uid && $post['parent']!==null))) {
        sql('DELETE FROM post WHERE id=?',[$id]);
        go($post['parent']===null?'':$back,'Removed.');
    }
    if ($action==='dismiss' && $mod) {
        sql("DELETE FROM mark WHERE post=? AND kind='report'",[$id]);
        go('?reports');
    }
    if (in_array($action,['report','save','vote'],true) && ($action==='report' || $post['parent']===null)) {
        $args=[$uid,$id,$action];
        if (!sql('INSERT OR IGNORE INTO mark VALUES (?,?,?)',$args)->rowCount() && $action!=='report')
            sql('DELETE FROM mark WHERE member=? AND post=? AND kind=?',$args);
        go($back,$action==='report'?'Reported for review.':'');
    }
    http_response_code(403);
    exit('Action unavailable.');
}
if (sql('SELECT 1 FROM pending_mail LIMIT 1')->fetchColumn()) {
    try { deliverForumMail($db); }
    catch (Throwable $error) { error_log('Forum email delivery deferred.'); }
}
$uri=explode('?',$_SERVER['REQUEST_URI'],2)[0];
$pretty=preg_match('~^/community/([0-9]+)(?:-[^/]+)?/?$~D',$uri,$parts);
$tid=$pretty?(int)$parts[1]:(int)field($_GET,'topic');
$thread=sql('SELECT * FROM post WHERE id=? AND parent IS NULL',[$tid])->fetch();
$page=max(1,min(1000000,(int)field($_GET,'page')));
$canonical=null;
if ($pretty || isset($_GET['topic'])) {
    if (!$thread || ($page>1 && !sql('SELECT 1 FROM post WHERE parent=? LIMIT 1 OFFSET ?',[$tid,($page-1)*30])->fetchColumn())) {
        http_response_code(404);
        exit('Discussion unavailable.');
    }
    $canonical=topicUrl($tid,$thread['title'],$page);
} elseif (!array_diff(array_keys($_GET),['category','page'])) {
    $params=[];
    if ($cat) $params['category']=$cat;
    if ($page>1) $params['page']=$page;
    $canonical='/community/'.($params?'?'.http_build_query($params):'');
}
if ($canonical===null && $uri!=='/community/') {
    header('Location: /community/?'.$_SERVER['QUERY_STRING'],true,302);
    exit;
}
if ($canonical===null) {
    header('X-Robots-Tag: noindex');
} elseif ($_SERVER['REQUEST_URI']!==$canonical) {
    header('Location: '.$canonical,true,301);
    exit;
}
$join=(isset($_GET['settings']) && !$me) || isset($_GET['join']) || (isset($_GET['new']) && !$me);
$confirm=isset($_GET['confirm']);
if ($join || $confirm) header('X-Robots-Tag: noindex');
// The author's email, shown to the site owner only, beside the username.
function ownerEmail(int|string|null $author): string {
    global $owner;
    if (!$owner || $author===null) return '';
    $email=sql('SELECT email FROM member WHERE id=?',[$author])->fetchColumn();
    return $email?' · <a href="mailto:'.esc($email).'">'.esc($email).'</a>':'';
}
function renderPost(array $row): void {
    global $me,$mod,$uid;
    $id=(int)$row['id'];
    echo '<article id="p'.$id.'"><div class="meta">@'.esc($row['handle']).ownerEmail($row['author']).' · '.gmdate('j M Y, H:i',$row['created']).' UTC</div>';
    echo '<div class="message">'.esc($row['body']).'</div><div class="actions">';
    if ($me && $row['author']!=$uid) button('report',$id,'Report');
    if ($mod || ($row['author']==$uid && $row['parent']!==null)) {
        echo '<details><summary>Remove</summary>';
        button('delete',$id,$row['parent']===null?'Delete topic and all replies':'Delete reply');
        echo '</details>';
    }
    echo '</div></article>';
}
?>
<!doctype html>
<html lang="en"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title><?=esc($thread['title'] ?? (CATEGORIES[$cat] ?? 'Community'))?><?=$page>1?' · Page '.$page:''?> · Dovy</title>
<?php if ($canonical!==null): ?>
<link rel="canonical" href="https://dovy.cc<?=esc($canonical)?>">
<?php endif ?>
<link rel="icon" href="/img/dovy-favicon.svg">
<link rel="stylesheet" href="/style.css"><link rel="stylesheet" href="/community.css">
<script src="/community-theme.js"></script><script defer src="/common.js"></script>
</head><body>
<header class="top"><nav class="wrap nav">
<a href="/" aria-label="Dovy home"><img class="logo logo-dark" src="/img/dovy-logo-dark.svg" alt="Dovy"><img class="logo logo-light" src="/img/dovy-logo-light.svg" alt="Dovy"></a>
<div class="links"><a href="/community/">Community</a><a href="/docs/index.html">Docs</a>
<?php if ($mod): ?><a href="/community/?admin">Forum admin</a><a href="/community/?reports">Reports</a><?php endif ?>
<?php if ($me): ?>
<a href="/community/?saved">Saved</a><a href="/community/?settings">Settings</a>

<?php button('logout',0,'Sign out @'.$me['handle']); ?>
<?php else: ?><a href="/community/?join">Sign in</a><?php endif ?>
<button type="button" class="theme" id="theme" aria-label="Switch theme">☀ Light</button>
</div></nav></header>
<main class="wrap forum">
<?php if ($siteOwner): ?><p>Site owner access active · <a href="/DvAdmin/">Manage session or sign out</a></p><?php endif ?>
<?php if ($notice): ?><p role="status"><?=esc($notice)?></p><?php endif ?>
<?php if ($join || $confirm): ?>
<div class="narrow">
<a href="/community/">← Back to discussions</a>
<?php if ($confirm && $pending): ?>
<h1><?=$existing?'Sign in':'Create your account'?></h1>
<p>Continue as <?=esc($pending)?>.</p>
<?php form('confirm'); ?>
<input type="hidden" name="challenge" value="<?=$_SESSION['pending']?>">
<?php if (!$existing): ?>
<label>Public username<input name="handle" required pattern="[a-zA-Z][a-zA-Z0-9_]{2,23}" maxlength="24" autocomplete="username"></label>
<p class="meta">Use 3–24 letters, numbers or underscores, starting with a letter. Your username and posts are public.</p>
<?php endif ?>
<button class="btn primary"><?=$existing?'Sign in':'Create account'?></button></form>
<?php else: ?>
<h1>Join the Dovy community</h1>
<?php if ($confirm): ?><p>This link has expired or was already used.</p><?php endif ?>
<p>Use your email to create an account or sign in. You can read every discussion without an account.</p>
<?php form('email'); ?>
<label>Email address<input name="email" type="email" autocomplete="email" required maxlength="254"></label>
<button class="btn primary">Email me a sign-in link</button></form>
<p class="meta">Your email is never shown to other members or visitors; only the site owner can see it. Joining the forum does not subscribe you to the newsletter.</p>
<?php endif ?></div>
<?php elseif (isset($_GET['settings']) && $me):
$auto=autoSubscribe($uid);
$subscriptions=sql('SELECT topic,title FROM subscription JOIN post ON post.id=topic
    WHERE member=? AND enabled=1 ORDER BY topic DESC LIMIT 21 OFFSET ?',[$uid,($page-1)*20])->fetchAll(); ?>
<div class="narrow"><h1>Email notifications</h1>
<article><h2>Automatic subscriptions · <?=$auto?'On':'Off'?></h2>
<p>Automatically subscribe when you start or reply to a discussion. You’ll get email when someone else replies. Changing this setting leaves existing subscriptions and unsubscribes in place.</p>
<div class="actions"><?php button($auto?'auto_off':'auto_on',0,$auto?'Turn off automatic subscriptions':'Turn on automatic subscriptions'); ?></div></article>
<h2>Subscribed discussions</h2>
<?php if (!$subscriptions): ?><p>No subscriptions on this page.</p><?php endif ?>
<?php foreach(array_slice($subscriptions,0,20) as $sub): ?>
<article class="actions"><a href="<?=topicUrl($sub['topic'],$sub['title'])?>"><?=esc($sub['title'])?></a>
<?php form('unsubscribe',$sub['topic']); ?><input type="hidden" name="from" value="settings">
<button>Unsubscribe</button></form></article>
<?php endforeach;
if ($page>1) echo '<a href="/community/?settings&amp;page='.($page-1).'">Previous</a> ';
if (count($subscriptions)>20) echo '<a href="/community/?settings&amp;page='.($page+1).'">Next</a>';
?></div>
<?php elseif (isset($_GET['new']) && $me): ?>
<div class="narrow"><a href="/community/">← Discussions</a><h1>Start a discussion</h1>
<?php form('topic'); ?>
<label>Category<select name="category"><?php foreach(CATEGORIES as $key=>$name): ?>
<option value="<?=$key?>" <?=$cat===$key?'selected':''?>><?=$name?></option><?php endforeach ?></select></label>
<label>Title<input required name="title" maxlength="100"></label>
<label>Message<textarea name="body" rows="10" required maxlength="5000"></textarea></label>
<p class="meta">Keep it about Dovy. Include the compiler version, platform and a small example when relevant. Posts are public. Leave out credentials and private data.</p>
<?php if (autoSubscribe($uid)): ?><p class="meta">You’ll receive email for replies. <a href="/community/?settings">Email settings</a></p><?php endif ?>
<button class="btn primary">Publish discussion</button></form></div>
<?php elseif ($thread): ?>
<a href="/community/?category=<?=$thread['category']?>">← <?=CATEGORIES[$thread['category']]?></a>
<h1><?=esc($thread['title'])?></h1>
<div class="actions">
<?php $votes=sql("SELECT count(*) FROM mark WHERE post=? AND kind='vote'",[$tid])->fetchColumn();
if ($me):
$marks=sql('SELECT kind FROM mark WHERE member=? AND post=?',[$uid,$tid])->fetchAll(PDO::FETCH_COLUMN);
button('vote',$tid,(in_array('vote',$marks)?'Remove vote':'Upvote').' · '.$votes);
button('save',$tid,in_array('save',$marks)?'Unsave':'Save discussion');
$subscription=sql('SELECT enabled FROM subscription WHERE topic=? AND member=?',[$tid,$uid])->fetchColumn();
button($subscription?'unsubscribe':'subscribe',$tid,$subscription?'Unsubscribe from emails':'Subscribe by email');
else: ?><span><?=$votes?> votes</span><?php endif ?></div>
<?php
$offset=($page-1)*30;
renderPost(sql('SELECT post.*,handle FROM post JOIN member ON member.id=author WHERE post.id=?',[$tid])->fetch());
$replies=sql('SELECT post.*,handle FROM post JOIN member ON member.id=author WHERE parent=? ORDER BY post.id LIMIT 31 OFFSET ?',[$tid,$offset])->fetchAll();
foreach(array_slice($replies,0,30) as $reply) renderPost($reply);
if ($page>1) echo '<a href="'.topicUrl($tid,$thread['title'],$page-1).'">Previous replies</a> ';
if (count($replies)>30) echo '<a href="'.topicUrl($tid,$thread['title'],$page+1).'">More replies →</a>';
if ($me): form('reply',$tid); ?>
<label>Reply as @<?=esc($me['handle'])?><textarea name="body" rows="5" required maxlength="5000"></textarea></label>
<?php if ($subscription===false && autoSubscribe($uid)): ?><p class="meta">Replying subscribes you to new replies by email. <a href="/community/?settings">Email settings</a></p><?php endif ?>
<button class="btn primary">Post reply</button></form>
<?php else: ?><a class="btn primary" href="/community/?join">Sign in to reply</a><?php endif ?>
<?php elseif (isset($_GET['admin']) && $mod): ?>
<h1>Forum administration</h1>
<p><a href="/community/?reports">Reported posts (<?=sql("SELECT count(DISTINCT post) FROM mark WHERE kind='report'")->fetchColumn()?>)</a> · <a href="/community/">Browse discussions</a></p>
<p>Forum admins can dismiss reports and remove replies or entire discussions: open “Remove topic” under a discussion in the list, or “Remove” under a post. Only the owner can change admin rights and see members’ email addresses.</p>
<?php if ($owner):
$find=field($_GET,'find');
$members=sql('SELECT id,handle,email,forum_admin.member AS delegated FROM member
    LEFT JOIN forum_admin ON forum_admin.member=member.id
    WHERE instr(lower(handle),lower(?))>0 OR instr(lower(email),lower(?))>0
    ORDER BY delegated IS NULL,handle LIMIT 21 OFFSET ?',
    [$find,$find,($page-1)*20])->fetchAll(); ?>
<h2>Verified members</h2>
<form method="get"><input type="hidden" name="admin" value="1">
<label>Find by username or email<input type="search" name="find" maxlength="254" value="<?=esc($find)?>"></label>
<button class="btn">Search</button></form>
<?php if (!$members): ?><p>No members found.</p><?php endif ?>
<?php foreach(array_slice($members,0,20) as $member):
$isOwner=$member['email']===OWNER;
$admin=$member['delegated']!==null; ?>
<article><strong>@<?=esc($member['handle'])?></strong> · <a href="mailto:<?=esc($member['email'])?>"><?=esc($member['email'])?></a> · <?=$isOwner?'Owner':($admin?'Forum admin':'Member')?>
<?php if (!$isOwner): ?>
<details><summary><?=$admin?'Revoke':'Grant'?> forum admin rights</summary>
<?php button($admin?'revoke':'grant',$member['id'],($admin?'Revoke rights for @':'Grant rights to @').$member['handle']); ?>
</details><?php endif ?></article>
<?php endforeach;
$base='?admin&amp;find='.rawurlencode($find).'&amp;page=';
if ($page>1) echo '<a href="'.$base.($page-1).'">Previous</a> ';
if (count($members)>20) echo '<a href="'.$base.($page+1).'">Next</a>';
endif ?>
<?php elseif (isset($_GET['reports']) && $mod): ?>
<h1>Reported posts</h1>
<?php foreach(sql("SELECT DISTINCT post.*,handle FROM post JOIN member ON member.id=author JOIN mark ON mark.post=post.id WHERE kind='report' ORDER BY post.id DESC") as $row):
renderPost($row); button('dismiss',$row['id'],'Dismiss report'); endforeach ?>
<?php else: ?>
<div class="heading"><div><p class="eyebrow">Dovy community</p><h1>Discussions</h1></div>
<a class="btn primary" href="<?=$me?'?new&amp;category='.$cat:'?join'?>"><?=$me?'Start a discussion':'Join the community'?></a></div>
<nav class="filters" aria-label="Categories">
<?php $saved=isset($_GET['saved']) && $me;
foreach([''=>'All topics']+CATEGORIES as $key=>$name): ?>
<a href="/community/<?=$key?'?category='.$key:''?>" <?=$cat===$key && !$saved?'aria-current="page"':''?>><?=$name?></a>
<?php endforeach ?></nav>
<div class="columns"><div>
<?php if ($saved): ?><h2>Saved discussions</h2><?php endif ?>
<?php
$rows=sql("SELECT p.*,handle,(SELECT count(*) FROM post WHERE parent=p.id) AS replies,
    (SELECT count(*) FROM mark WHERE post=p.id AND kind='vote') AS votes
    FROM post p JOIN member ON member.id=p.author WHERE p.parent IS NULL
    AND (?='' OR p.category=?) AND (CAST(? AS INTEGER)=0 OR EXISTS(SELECT 1 FROM mark WHERE member=? AND post=p.id AND kind='save'))
    ORDER BY p.id DESC LIMIT 21 OFFSET ?",[$cat,$cat,(int)$saved,$uid,($page-1)*20])->fetchAll();
if (!$rows): ?>
<article><h2><?=$saved?'No saved discussions':'No discussions here yet'?></h2>
<p><?=$saved?'Use Save discussion on a topic to find it here.':'Start with a question about Dovy or share a small example from your project.'?></p>
<a href="<?=$me?'?new&amp;category='.$cat:'?join'?>"><?=$me?'Start a discussion':'Sign in to start a discussion'?> →</a></article>
<?php endif; foreach(array_slice($rows,0,20) as $row): ?>
<article><div class="meta"><?=CATEGORIES[$row['category']]?> · @<?=esc($row['handle'])?><?=ownerEmail($row['author'])?> · <?=gmdate('j M Y',$row['created'])?></div>
<h3><a href="<?=topicUrl($row['id'],$row['title'])?>"><?=esc($row['title'])?></a></h3>
<span class="meta"><?=$row['replies']?> replies · <?=$row['votes']?> votes</span>
<?php if ($mod): ?><details><summary>Remove topic</summary>
<?php button('delete',(int)$row['id'],'Delete topic and all replies'); ?></details><?php endif ?></article>
<?php endforeach;
$base=$saved?'/community/?saved':'/community/'.($cat?'?category='.$cat:'');
$prefix=$base.(str_contains($base,'?')?'&amp;':'?').'page=';
if ($page>1) echo '<a href="'.($page===2?$base:$prefix.($page-1)).'">Previous</a> ';
if (count($rows)>20) echo '<a href="'.$prefix.($page+1).'">More topics →</a>';
?></div>
<aside><h3>Discussion ideas</h3><p class="meta">Suggested questions based on the project docs</p>
<?php foreach($cat?GUIDES[$cat]:array_map(fn($items)=>$items[0],GUIDES) as [$label,$url,$prompt]): ?>
<div class="idea"><a href="<?=esc($url)?>"><?=esc($label)?> ↗</a><p><?=esc($prompt)?></p></div>
<?php endforeach ?>
<a href="<?=REPO?>spec/roadmap.md">Implementation status ↗</a>
</aside></div>
<?php endif ?>
</main></body></html>
