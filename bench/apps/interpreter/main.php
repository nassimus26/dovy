<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// interpreter in PHP, written as main.dovy is: classes for the tree's
// nodes, an array of slots for the variables, held by an object as PHP
// arrays are values.

final class Env { public array $slots = []; }

final class Num {
    public function __construct(public int $value) {}
    public function eval(Env $env): int { return $this->value; }
}

final class Variable {
    public function __construct(public int $slot) {}
    public function eval(Env $env): int { return $env->slots[$this->slot]; }
}

final class Bin {
    public function __construct(public string $op, public $left, public $right) {}
    public function eval(Env $env): int {
        $a = $this->left->eval($env);
        $b = $this->right->eval($env);
        switch ($this->op) {
            case '+': return $a + $b;
            case '*': return $a * $b;
            case '/': return intdiv($a, $b);
            case '%': return $a % $b;
            case '<': return $a < $b ? 1 : 0;
            default: return $a === $b ? 1 : 0;
        }
    }
}

final class Assign {
    public function __construct(public int $slot, public $value) {}
    public function run(Env $env): void { $env->slots[$this->slot] = $this->value->eval($env); }
}

final class IfElse {
    public function __construct(public $test, public array $yes, public array $otherwise) {}
    public function run(Env $env): void {
        if ($this->test->eval($env) !== 0) {
            foreach ($this->yes as $s) $s->run($env);
        } else {
            foreach ($this->otherwise as $s) $s->run($env);
        }
    }
}

final class Loop {
    public function __construct(public $test, public array $body) {}
    public function run(Env $env): void {
        while ($this->test->eval($env) !== 0) {
            foreach ($this->body as $s) $s->run($env);
        }
    }
}

// A token: a number (kind 0), a name (1), a symbol (2) or the end (3).
function tokens(string $source): array {
    $out = [];
    $i = 0;
    $n = strlen($source);
    while ($i < $n) {
        $c = $source[$i];
        if ($c === ' ' || $c === "\n") {
            $i++;
        } elseif ($c >= '0' && $c <= '9') {
            $value = 0;
            while ($i < $n && $source[$i] >= '0' && $source[$i] <= '9') {
                $value = $value * 10 + ord($source[$i]) - 48;
                $i++;
            }
            $out[] = [0, '', $value];
        } elseif ($c >= 'a' && $c <= 'z') {
            $start = $i;
            while ($i < $n && (($source[$i] >= 'a' && $source[$i] <= 'z') || ($source[$i] >= '0' && $source[$i] <= '9'))) $i++;
            $out[] = [1, substr($source, $start, $i - $start), 0];
        } elseif ($c === '=' && $i + 1 < $n && $source[$i + 1] === '=') {
            $out[] = [2, '==', 0];
            $i += 2;
        } else {
            $out[] = [2, $c, 0];
            $i++;
        }
    }
    $out[] = [3, '', 0];
    return $out;
}

final class Parser {
    public int $at = 0;
    public array $names = [];

    public function __construct(public array $tokens) {}

    function slot(string $name): int {
        if (isset($this->names[$name])) return $this->names[$name];
        $made = count($this->names);
        $this->names[$name] = $made;
        return $made;
    }

    function symbol(string $text): bool {
        $t = $this->tokens[$this->at];
        return $t[0] === 2 && $t[1] === $text;
    }

    function skip(string $text): void {
        if (!$this->symbol($text)) throw new Exception("expected $text");
        $this->at++;
    }

    function primary() {
        $t = $this->tokens[$this->at++];
        if ($t[0] === 0) return new Num($t[2]);
        if ($t[0] === 1) return new Variable($this->slot($t[1]));
        $inner = $this->comparison();
        $this->skip(')');
        return $inner;
    }

    function product() {
        $left = $this->primary();
        while ($this->symbol('*') || $this->symbol('/') || $this->symbol('%')) {
            $op = $this->tokens[$this->at++][1];
            $left = new Bin($op, $left, $this->primary());
        }
        return $left;
    }

    function sum() {
        $left = $this->product();
        while ($this->symbol('+')) {
            $this->at++;
            $left = new Bin('+', $left, $this->product());
        }
        return $left;
    }

    function comparison() {
        $left = $this->sum();
        if ($this->symbol('<')) { $this->at++; return new Bin('<', $left, $this->sum()); }
        if ($this->symbol('==')) { $this->at++; return new Bin('=', $left, $this->sum()); }
        return $left;
    }

    function block(): array {
        $this->skip('{');
        $out = [];
        while (!$this->symbol('}')) $out[] = $this->statement();
        $this->skip('}');
        return $out;
    }

    function statement() {
        $t = $this->tokens[$this->at++];
        if ($t[1] === 'while') {
            $test = $this->comparison();
            return new Loop($test, $this->block());
        }
        if ($t[1] === 'if') {
            $test = $this->comparison();
            $yes = $this->block();
            $otherwise = [];
            if ($this->tokens[$this->at][0] === 1 && $this->tokens[$this->at][1] === 'else') {
                $this->at++;
                $otherwise = $this->block();
            }
            return new IfElse($test, $yes, $otherwise);
        }
        $target = $this->slot($t[1]);
        $this->skip('=');
        $value = $this->comparison();
        $this->skip(';');
        return new Assign($target, $value);
    }

    function program(): array {
        $out = [];
        while ($this->tokens[$this->at][0] !== 3) $out[] = $this->statement();
        return $out;
    }
}

function source(int $size): string {
    $text = '';
    for ($v = 0; $v < 16; $v++) $text .= "v$v = " . ($v + 1) . ";\n";
    $text .= "n = 0;\nwhile n < $size {\n";
    $x = 1;
    for ($i = 0; $i < 120; $i++) {
        $x = $x * 48271 % 2147483647;
        $a = $x % 16;
        $b = intdiv($x, 16) % 16;
        $c = intdiv($x, 256) % 16;
        $k = intdiv($x, 4096) % 97 + 2;
        switch (intdiv($x, 1048576) % 4) {
            case 0:
                $text .= "v$a = (v$b * $k + v$c) % 9973;\n";
                break;
            case 1:
                $test = $k % 2 === 0 ? '<' : '==';
                $text .= "if v$b $test v$c { v$a = (v$a + $k) % 9973; } else { v$a = (v$a * 3 + v$b) % 9973; }\n";
                break;
            case 2:
                $text .= "v$a = (v$b + v$c * v$c + $k) % 9973;\n";
                break;
            default:
                $text .= "t = 0; while t < " . ($k % 5 + 1) . " { t = t + 1; v$a = (v$a + v$b / (t + 1) + t) % 9973; }\n";
        }
    }
    return $text . "n = n + 1;\n}\n";
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$all = tokens(source($size));
$parser = new Parser($all);
$program = $parser->program();
$env = new Env();
$env->slots = array_fill(0, count($parser->names), 0);
foreach ($program as $s) $s->run($env);
$sum = 0;
for ($v = 0; $v < 16; $v++) $sum = ($sum * 31 + $env->slots[$parser->names["v$v"]]) % 1000000007;
echo count($all), ' ', $sum, "\n";
