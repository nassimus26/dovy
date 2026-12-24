<?php
declare(strict_types=1);
if (function_exists('opcache_reset')) @opcache_reset();

$localData = __DIR__ . '/data/forum.sqlite';
$localFile = __DIR__ . '/.dovy-community/forum.sqlite';
$parentFile = dirname(__DIR__) . '/.dovy-community/forum.sqlite';

echo "localData: " . ($localData) . " (is_file: " . (is_file($localData)?'yes':'no') . ")\n";
echo "parentFile: " . ($parentFile) . " (is_file: " . (is_file($parentFile)?'yes':'no') . ")\n";

$dbFile = $parentFile;
foreach ([$localData, $localFile, $parentFile] as $candidate) {
    if (is_file($candidate)) {
        try {
            $testDb = new PDO('sqlite:'.$candidate, null, null, [PDO::ATTR_TIMEOUT=>2]);
            $count = (int)$testDb->query('SELECT count(*) FROM post')->fetchColumn();
            echo "Candidate $candidate: count=$count\n";
            if ($count > 0) {
                $dbFile = $candidate;
                break;
            }
        } catch (Throwable $e) {
            echo "Candidate $candidate error: " . $e->getMessage() . "\n";
        }
    }
}
echo "Selected dbFile: $dbFile\n";
try {
    $db = new PDO('sqlite:'.$dbFile);
    $rows = $db->query('SELECT title FROM post WHERE parent IS NULL')->fetchAll(PDO::FETCH_COLUMN);
    print_r($rows);
} catch (Throwable $e) {
    echo "Query error: " . $e->getMessage() . "\n";
}
