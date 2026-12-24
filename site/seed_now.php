<?php
declare(strict_types=1);
if (function_exists('opcache_invalidate')) {
    @opcache_invalidate(__DIR__ . '/seed_community.php', true);
}
require_once __DIR__ . '/seed_community.php';
seedDatabase(dirname(__DIR__) . '/.dovy-community/forum.sqlite', true);
seedDatabase(__DIR__ . '/data/forum.sqlite', true);
echo "RESEEDED_SUCCESSFULLY\n";
