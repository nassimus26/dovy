<?php
declare(strict_types=1);
require_once __DIR__ . '/seed_community.php';
seedDatabase(dirname(__DIR__) . '/.dovy-community/forum.sqlite', true);
seedDatabase(__DIR__ . '/data/forum.sqlite', true);
echo "Force seeded 3 new topics on server.\n";
