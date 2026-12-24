<?php
declare(strict_types=1);

function seedDatabase(string $dbPath): void {
    $dir = dirname($dbPath);
    if (!is_dir($dir) && !mkdir($dir, 0700) && !is_dir($dir)) {
        throw new RuntimeException("Cannot create $dir");
    }

    $db = new PDO("sqlite:$dbPath", null, null, [
        PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
        PDO::ATTR_TIMEOUT => 5,
        PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC
    ]);

    $db->exec('PRAGMA foreign_keys=ON;
        CREATE TABLE IF NOT EXISTS member(id INTEGER PRIMARY KEY, email TEXT UNIQUE, handle TEXT UNIQUE COLLATE NOCASE);
        CREATE TABLE IF NOT EXISTS forum_admin(member INTEGER PRIMARY KEY REFERENCES member(id) ON DELETE CASCADE);
        CREATE TABLE IF NOT EXISTS login(hash TEXT PRIMARY KEY, email TEXT, expires INTEGER);
        CREATE TABLE IF NOT EXISTS attempts(bucket TEXT, at INTEGER);
        CREATE INDEX IF NOT EXISTS rate ON attempts(bucket, at);
        CREATE TABLE IF NOT EXISTS post(id INTEGER PRIMARY KEY AUTOINCREMENT, author INTEGER REFERENCES member,
            parent INTEGER REFERENCES post ON DELETE CASCADE, category TEXT, title TEXT, body TEXT, created INTEGER);
        CREATE INDEX IF NOT EXISTS replies ON post(parent, id);
        CREATE TABLE IF NOT EXISTS manual_only(member INTEGER PRIMARY KEY REFERENCES member ON DELETE CASCADE);
        CREATE TABLE IF NOT EXISTS subscription(topic INTEGER REFERENCES post ON DELETE CASCADE,
            member INTEGER REFERENCES member ON DELETE CASCADE, enabled INTEGER NOT NULL,
            PRIMARY KEY(topic, member));
        CREATE TABLE IF NOT EXISTS pending_mail(topic INTEGER, member INTEGER,
            reply INTEGER REFERENCES post ON DELETE CASCADE, PRIMARY KEY(topic, member));
        CREATE TABLE IF NOT EXISTS mark(member INTEGER REFERENCES member, post INTEGER REFERENCES post ON DELETE CASCADE,
            kind TEXT, PRIMARY KEY(member, post, kind));
        CREATE INDEX IF NOT EXISTS tally ON mark(post, kind)');

    $count = (int)$db->query("SELECT count(*) FROM post WHERE parent IS NULL")->fetchColumn();
    if ($count > 0) {
        return;
    }

    $members = [
        ['admin@dovy.cc', 'Admin'],
        ['alex@example.org', 'Alex_Dev'],
        ['sarah@example.org', 'Sarah_C'],
        ['kaelen@example.org', 'Kaelen'],
        ['devon@example.org', 'Devon_R'],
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

    $now = time() - 86400 * 3;

    $topics = [
        [
            'category' => 'start',
            'author' => 'Alex_Dev',
            'title' => 'How do I install Dovy on macOS or Linux?',
            'body' => "I'm trying out Dovy for the first time. Is there a quick install command or homebrew formula, and how do I verify my installation?",
            'reply' => "Welcome Alex! You can install Dovy using our quick install script or package managers as detailed in [Installing Dovy](../docs/01-getting-started.html). You can verify your setup with `dovy --version` and run your first script with `dovy run`."
        ],
        [
            'category' => 'design',
            'author' => 'Sarah_C',
            'title' => 'When should I use value records vs class or shared class?',
            'body' => "I'm coming from languages with classes everywhere. In Dovy, what's the core rule of thumb for choosing between `value` records and classes?",
            'reply' => "Great question, Sarah. `value` types are inline, immutable-by-default, copied on assignment, and managed without reference counting overhead, making them ideal for data models and domain objects. `class` handles reference semantics, while `shared class` allows safe concurrent sharing across fibers. For a deep dive into ownership and memory layout, check out the [Memory model documentation](../docs/02-memory-model.html)."
        ],
        [
            'category' => 'perf',
            'author' => 'Kaelen',
            'title' => 'How does Dovy achieve zero-pause memory management without a GC?',
            'body' => "Curious about Dovy's runtime. How does it handle memory safety and allocations without traditional garbage collection pauses?",
            'reply' => "Dovy uses deterministic reference counting combined with compile-time borrow/ownership checks (O2/O3 optimization passes) to free objects precisely when they go out of scope, avoiding runtime GC pauses entirely. Read more about the compilation model and performance in [Performance](../docs/18-performance.html) and the [Memory model](../docs/02-memory-model.html)."
        ],
        [
            'category' => 'db',
            'author' => 'Devon_R',
            'title' => 'How do reactive live queries work in Dovy-DB?',
            'body' => "I love the idea of reactive data layers. How do live queries notify my code when rows change in Dovy-DB?",
            'reply' => "`s.live(...)` subscribes directly to a live query, pushing snapshots and incremental events (`Added`, `Changed`, `Removed`) to your fibers without polling. See the [Reactive API guide](../dovy-db/reactive.html) for complete code examples."
        ],
        [
            'category' => 'show',
            'author' => 'Elena_M',
            'title' => 'Building a lightweight HTTP web service with controllers and routes',
            'body' => "What does a basic controller-based HTTP web service look like in Dovy with input validation and typed routing?",
            'reply' => "Dovy makes web services remarkably concise using `@Controller` annotations, typed repositories, and built-in JSON/validation rules. Check out the [Web services guide](../docs/10-web-services.html) for a complete walkthrough."
        ],
    ];

    $topicStmt = $db->prepare("INSERT INTO post(author, parent, category, title, body, created) VALUES (?, NULL, ?, ?, ?, ?)");
    $replyStmt = $db->prepare("INSERT INTO post(author, parent, category, title, body, created) VALUES (?, ?, NULL, '', ?, ?)");

    foreach ($topics as $i => $t) {
        $authorId = $memberIds[$t['author']];
        $created = $now + ($i * 3600);
        $topicStmt->execute([$authorId, $t['category'], $t['title'], $t['body'], $created]);
        $topicId = (int)$db->lastInsertId();

        $replyCreated = $created + 1800;
        $replyStmt->execute([$memberIds['Admin'], $topicId, $t['reply'], $replyCreated]);
    }
}

seedDatabase(dirname(__DIR__) . '/.dovy-community/forum.sqlite');
seedDatabase(__DIR__ . '/data/forum.sqlite');
echo "Successfully seeded community databases.\n";
