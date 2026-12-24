<?php
$localData = __DIR__ . '/data/forum.sqlite';
echo "localData exists: " . (is_file($localData) ? 'yes' : 'no') . "\n";
if (is_file($localData)) {
    try {
        $db = new PDO('sqlite:'.$localData);
        $count = $db->query('SELECT count(*) FROM post')->fetchColumn();
        echo "posts count: $count\n";
    } catch (Throwable $e) {
        echo "error: " . $e->getMessage() . "\n";
    }
}
