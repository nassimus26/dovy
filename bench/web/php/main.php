<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The web service of bench/web in PHP: Workerman, whose processes stay between
// requests, and PDO with prepared statements. A process answers one request at
// a time, so there are several for each processor core.

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Workerman\Connection\TcpConnection;
use Workerman\Protocols\Http\Request;
use Workerman\Protocols\Http\Response;
use Workerman\Worker;

const ROWS = 10000;

final class Database {
    private PDOStatement $read, $write;

    public function __construct() {
        $db = new PDO('pgsql:host=127.0.0.1;port=' . getenv('DB_PORT') . ';dbname=bench', 'bench', '', [
            PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
            PDO::ATTR_EMULATE_PREPARES => false,
            PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC,
        ]);
        $this->read = $db->prepare('select id, random_number as "randomNumber" from world where id = ?');
        $this->write = $db->prepare('update world set random_number = w.n from unnest(?::int[], ?::int[]) w(id, n) where world.id = w.id');
    }

    public function find(int $id): array {
        $this->read->execute([$id]);
        return $this->read->fetch();
    }

    /** Reads the rows, gives each a new number, and writes them in one statement. */
    public function change(array $ids): array {
        $found = array_map($this->find(...), $ids);
        foreach ($found as &$w) $w['randomNumber'] = randomId();
        unset($w);
        $this->write->execute(['{' . implode(',', $ids) . '}', '{' . implode(',', array_column($found, 'randomNumber')) . '}']);
        return $found;
    }
}

function randomId(): int {
    return mt_rand(1, ROWS);
}

function wanted(Request $request): int {
    return min(max((int)$request->get('n', 1), 1), 500);
}

function distinct(int $n): array {
    $ids = [];
    while (count($ids) < $n) $ids[randomId()] = true;
    ksort($ids);
    return array_keys($ids);
}

$cores = substr_count(shell_exec('taskset -cp ' . getmypid()) ?: '', ',') + 1;
$worker = new Worker('http://127.0.0.1:' . getenv('PORT'));
$worker->count = 16 * $cores;
$worker->reusePort = false;
$worker->onWorkerStart = function () use (&$db) {
    $db = new Database();
};
$worker->onMessage = function (TcpConnection $connection, Request $request) use (&$db) {
    $found = match ($request->path()) {
        '/json' => ['message' => 'Hello, World!'],
        '/db' => $db->find(randomId()),
        '/queries' => array_map(fn() => $db->find(randomId()), range(1, wanted($request))),
        '/updates' => $db->change(distinct(wanted($request))),
        default => null,
    };
    $connection->send(new Response($found === null ? 404 : 200, ['Content-Type' => 'application/json'], json_encode($found)));
};
Worker::$logFile = '/dev/null';
Worker::$pidFile = sys_get_temp_dir() . '/dovy-web-php.pid';
Worker::runAll();
