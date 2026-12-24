<?php
$localData = __DIR__ . '/data/forum.sqlite';
echo "DB: $localData\n";
try {
    $db = new PDO('sqlite:'.$localData);
    $rows = $db->query('SELECT title FROM post WHERE parent IS NULL')->fetchAll(PDO::FETCH_COLUMN);
    print_r($rows);
} catch (Throwable $e) {
    echo "Error: " . $e->getMessage() . "\n";
}
