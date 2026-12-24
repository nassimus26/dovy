<?php
declare(strict_types=1);
if (function_exists('opcache_reset')) @opcache_reset();

const SITE_MAIL_DAILY_LIMIT = 160;
const SITE_MAIL_RESERVED = 40;

// The owner's private address is kept out of this public repository: the file
// .dovy-owner-email beside the site folder (never deployed) holds it. Without
// it, the public contact address is the owner.
if (!defined('OWNER')) {
    $ownerFile = dirname(__DIR__) . '/.dovy-owner-email';
    $ownerEmail = is_file($ownerFile) ? strtolower(trim((string)file_get_contents($ownerFile))) : '';
    define('OWNER', filter_var($ownerEmail, FILTER_VALIDATE_EMAIL) ? $ownerEmail : 'nmoualek@dovy.cc');
    unset($ownerFile, $ownerEmail);
}

// All site mail uses one private ledger. Reserve before handing off to PHP,
// including failures. Hold the lock through handoff and timestamp completion.
function siteMail(string $email,string $subject,string $body,bool $notification=false): bool {
    $dir=dirname(__DIR__).'/.dovy-mail';
    if (!is_dir($dir) && !@mkdir($dir,0700) && !is_dir($dir)) return false;
    $lock=fopen($dir.'/send.lock','c');
    if (!$lock || !flock($lock,LOCK_EX|LOCK_NB)) return false;
    try {
        $ledger=new PDO('sqlite:'.$dir.'/quota.sqlite');
        $ledger->exec('CREATE TABLE IF NOT EXISTS attempt(at REAL NOT NULL)');
        $ledger->prepare('DELETE FROM attempt WHERE at<=?')->execute([microtime(true)-86400]);
        [$count,$last]=$ledger->query('SELECT count(*),max(at) FROM attempt')->fetch(PDO::FETCH_NUM);
        $limit=SITE_MAIL_DAILY_LIMIT-($notification ? SITE_MAIL_RESERVED : 0);
        if ($count >= $limit) return false;
        while (($delay=(float)$last+10.001-microtime(true))>0) {
            if ($notification || $delay>11) return false;
            usleep((int)ceil(min(0.9,$delay)*1000000));
        }
        $ledger->prepare('INSERT INTO attempt VALUES (?)')->execute([microtime(true)]);
        $id=$ledger->lastInsertId();
        try {
            return mail($email,$subject,$body,['From'=>'Dovy <nmoualek@dovy.cc>',
                'Auto-Submitted'=>'auto-generated','Content-Type'=>'text/plain; charset=UTF-8']);
        } finally {
            $ledger->prepare('UPDATE attempt SET at=? WHERE rowid=?')->execute([microtime(true),$id]);
        }
    } finally {
        fclose($lock);
    }
}

// One pending email per topic and recipient. Recheck consent at delivery.
function deliverForumMail(PDO $db): bool {
    require_once __DIR__.'/community-url.php';
    $db->exec('BEGIN IMMEDIATE');
    try {
        $row=$db->query('SELECT q.rowid AS job,q.topic,q.reply,m.email,t.title,a.handle,
            (SELECT count(*) FROM post WHERE parent=q.topic AND id<q.reply) AS position
            FROM pending_mail q JOIN subscription s USING(topic,member)
            JOIN member m ON m.id=q.member JOIN post t ON t.id=q.topic
            JOIN post r ON r.id=q.reply JOIN member a ON a.id=r.author
            WHERE s.enabled=1 AND r.author<>q.member ORDER BY q.rowid LIMIT 1')->fetch(PDO::FETCH_ASSOC);
        if (!$row) return false;
        $link='https://dovy.cc'.topicUrl($row['topic'],$row['title'],1+intdiv($row['position'],30)).'#p'.$row['reply'];
        $body="@{$row['handle']} replied to {$row['title']} on Dovy.\n\nRead the reply:\n$link"
            ."\n\nTo stop these emails, sign in and choose Unsubscribe on the discussion."
            ."\nManage subscriptions: https://dovy.cc/community/?settings";
        if (!siteMail($row['email'],'New reply in a Dovy discussion',$body,true)) return false;
        $db->prepare('DELETE FROM pending_mail WHERE rowid=?')->execute([$row['job']]);
        return true;
    } finally {
        $db->exec('COMMIT');
    }
}

// Schedule with PHP CLI for delivery even when nobody visits the forum.
if (PHP_SAPI==='cli' && realpath($_SERVER['SCRIPT_FILENAME'])===__FILE__) {
    $localData = __DIR__ . '/data/forum.sqlite';
    $localFile = __DIR__ . '/.dovy-community/forum.sqlite';
    $parentFile = dirname(__DIR__) . '/.dovy-community/forum.sqlite';
    $file = $localData;
    foreach ([$localData, $localFile, $parentFile] as $candidate) {
        if (is_file($candidate)) {
            try {
                $testDb = new PDO('sqlite:'.$candidate, null, null, [PDO::ATTR_TIMEOUT=>2]);
                if ((int)$testDb->query('SELECT count(*) FROM post')->fetchColumn() > 0) {
                    $file = $candidate;
                    break;
                }
            } catch (Throwable $e) {}
        }
    }
    if (!is_file($file)) exit;
    $db=new PDO('sqlite:'.$file);
    $db->exec('PRAGMA foreign_keys=ON');
    for ($i=0;$i<6;$i++) {
        if ($i) sleep(11);
        if (!deliverForumMail($db)) break;
    }
}
