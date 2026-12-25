<?php
declare(strict_types=1);

$parentDir = dirname(__DIR__) . '/.dovy-community';
if (!is_dir($parentDir)) @mkdir($parentDir, 0700, true);
$dbFile = $parentDir . '/forum.sqlite';

$db = new PDO("sqlite:$dbFile", null, null, [
    PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
    PDO::ATTR_TIMEOUT => 5,
    PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC
]);

$checkStmt = $db->prepare("SELECT count(*) FROM post WHERE title = ? AND parent IS NULL");
$members = [
    ['admin@dovy.cc', 'Admin'],
    ['alex@example.org', 'Alex_Dev'],
    ['sarah@example.org', 'Sarah_C'],
    ['kaelen@example.org', 'Kaelen'],
    ['elena@example.org', 'Elena_M'],
];
$memberIds = [];
$mStmt = $db->prepare("INSERT OR IGNORE INTO member(email, handle) VALUES (?, ?)");
$mIdStmt = $db->prepare("SELECT id FROM member WHERE email = ?");

foreach ($members as [$email, $handle]) {
    $mStmt->execute([$email, $handle]);
    $mIdStmt->execute([$email]);
    $memberIds[$handle] = (int)$mIdStmt->fetchColumn();
}

$db->prepare("INSERT OR IGNORE INTO forum_admin(member) VALUES (?)")->execute([$memberIds['Admin']]);

$now = time() - 86400;

$newTopics = [
    [
        'category' => 'design',
        'author' => 'Alex_Dev',
        'title' => 'Does Dovy support reflection like Java?',
        'body' => "I am coming from Java where runtime reflection is heavily used for frameworks and annotations. Does Dovy support runtime reflection, or does it handle type introspection differently?",
        'reply' => "Dovy favors compile-time reflection (`comptime`) and code generation over heavy runtime reflection to ensure maximum performance and zero-overhead type safety. You can inspect annotations and type metadata at compile time. Read more in [Annotations and compile-time evaluation](../spec/13-annotations-and-comptime.html) and the [Language guide](../docs/08-language-guide.html)."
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

$added = 0;
foreach ($newTopics as $i => $t) {
    $checkStmt->execute([$t['title']]);
    if ((int)$checkStmt->fetchColumn() === 0) {
        $authorId = $memberIds[$t['author']];
        $created = $now + ($i * 3600);
        $topicStmt->execute([$authorId, $t['category'], $t['title'], $t['body'], $created]);
        $topicId = (int)$db->lastInsertId();

        $replyCreated = $created + 1800;
        $replyStmt->execute([$memberIds['Admin'], $topicId, $t['reply'], $replyCreated]);
        $added++;
    }
}

echo "ADDED_${added}_NEW_TOPICS\n";
