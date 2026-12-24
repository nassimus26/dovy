<?php
declare(strict_types=1);
$localData = __DIR__ . '/data/forum.sqlite';
$parentDir = dirname(__DIR__) . '/.dovy-community';
$parentFile = $parentDir . '/forum.sqlite';

if (is_file($parentFile)) {
    @unlink($parentFile);
    @unlink($parentFile.'-wal');
    @unlink($parentFile.'-shm');
}
if (!is_dir($parentDir)) @mkdir($parentDir, 0700, true);
@copy($localData, $parentFile);
echo "FORCED_UPDATE_SUCCESS\n";
