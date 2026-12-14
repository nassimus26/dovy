<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in PHP, written as main.dovy is: a tree of values written out as
// JSON text by hand, parsed back by a recursive-descent parser, summed,
// and written again. json_encode and json_decode are not used: they are
// the engine's C, not the language.

const T_NULL = 0, T_BOOL = 1, T_INT = 2, T_STR = 3, T_ARR = 4, T_OBJ = 5;

final class Value {
    public array $items = [];
    public array $keys = [];

    public function __construct(public int $tag, public int $n = 0, public string $s = '') {}

    public function put(string $key, Value $item): Value {
        $this->keys[] = $key;
        $this->items[] = $item;
        return $this;
    }

    public function field(string $key): ?Value {
        foreach ($this->keys as $i => $k) {
            if ($k === $key) return $this->items[$i];
        }
        return null;
    }
}

function record(int $i, int $x): Value {
    $tags = new Value(T_ARR);
    $tags->items[] = new Value(T_STR, 0, 't' . ($x % 7));
    $tags->items[] = new Value(T_STR, 0, 't' . (intdiv($x, 7) % 11));
    if ($x % 3 == 0) $tags->items[] = new Value(T_STR, 0, 't' . (intdiv($x, 77) % 13));
    $r = (new Value(T_OBJ))
        ->put('id', new Value(T_INT, $i))
        ->put('name', new Value(T_STR, 0, 'user-' . ($x % 10000)))
        ->put('active', new Value(T_BOOL, $x % 2 == 0 ? 1 : 0))
        ->put('score', new Value(T_INT, $x % 1000 - 500))
        ->put('tags', $tags)
        ->put('pos', (new Value(T_OBJ))->put('x', new Value(T_INT, $x % 640))->put('y', new Value(T_INT, intdiv($x, 640) % 480)));
    if ($x % 5 == 0) $r->put('note', new Value(T_STR, 0, "said \"hi\"\\\n\tbye"));
    if ($x % 11 == 0) $r->put('parent', new Value(T_NULL));
    return $r;
}

function write_str(string $s, string &$out): void {
    $out .= '"';
    $n = strlen($s);
    for ($i = 0; $i < $n; $i++) {
        $c = $s[$i];
        if ($c === '"') $out .= '\\"';
        elseif ($c === '\\') $out .= '\\\\';
        elseif ($c === "\n") $out .= '\\n';
        elseif ($c === "\t") $out .= '\\t';
        else $out .= $c;
    }
    $out .= '"';
}

function write(Value $v, string &$out): void {
    switch ($v->tag) {
        case T_NULL: $out .= 'null'; break;
        case T_BOOL: $out .= $v->n ? 'true' : 'false'; break;
        case T_INT: $out .= $v->n; break;
        case T_STR: write_str($v->s, $out); break;
        case T_ARR:
            $out .= '[';
            foreach ($v->items as $i => $item) {
                if ($i > 0) $out .= ',';
                write($item, $out);
            }
            $out .= ']';
            break;
        default:
            $out .= '{';
            foreach ($v->items as $i => $item) {
                if ($i > 0) $out .= ',';
                write_str($v->keys[$i], $out);
                $out .= ':';
                write($item, $out);
            }
            $out .= '}';
    }
}

final class Parser {
    public int $i = 0;
    private int $len;

    public function __construct(private string $s) {
        $this->len = strlen($s);
    }

    private function skip(): void {
        $s = $this->s;
        while ($this->i < $this->len) {
            $c = $s[$this->i];
            if ($c !== ' ' && $c !== "\n" && $c !== "\t" && $c !== "\r") break;
            $this->i++;
        }
    }

    private function string(): string {
        $s = $this->s;
        $this->i++; // the opening quote
        $out = '';
        $start = $this->i;
        while (true) {
            $c = $s[$this->i];
            if ($c === '"') {
                $out .= substr($s, $start, $this->i - $start);
                $this->i++;
                return $out;
            }
            if ($c === '\\') {
                $out .= substr($s, $start, $this->i - $start);
                $e = $s[$this->i + 1];
                $out .= $e === 'n' ? "\n" : ($e === 't' ? "\t" : $e);
                $this->i += 2;
                $start = $this->i;
            } else {
                $this->i++;
            }
        }
    }

    public function value(): Value {
        $this->skip();
        $s = $this->s;
        $c = $s[$this->i];
        if ($c === '{') {
            $this->i++;
            $v = new Value(T_OBJ);
            $this->skip();
            if ($s[$this->i] === '}') {
                $this->i++;
                return $v;
            }
            while (true) {
                $this->skip();
                $key = $this->string();
                $this->skip();
                $this->i++; // the colon
                $v->put($key, $this->value());
                $this->skip();
                if ($s[$this->i++] === '}') return $v;
            }
        }
        if ($c === '[') {
            $this->i++;
            $v = new Value(T_ARR);
            $this->skip();
            if ($s[$this->i] === ']') {
                $this->i++;
                return $v;
            }
            while (true) {
                $v->items[] = $this->value();
                $this->skip();
                if ($s[$this->i++] === ']') return $v;
            }
        }
        if ($c === '"') return new Value(T_STR, 0, $this->string());
        if ($c === 't') {
            $this->i += 4;
            return new Value(T_BOOL, 1);
        }
        if ($c === 'f') {
            $this->i += 5;
            return new Value(T_BOOL, 0);
        }
        if ($c === 'n') {
            $this->i += 4;
            return new Value(T_NULL);
        }
        $negative = $c === '-';
        if ($negative) $this->i++;
        $n = 0;
        while ($this->i < $this->len && ctype_digit($s[$this->i])) {
            $n = $n * 10 + (ord($s[$this->i]) - 48);
            $this->i++;
        }
        return new Value(T_INT, $negative ? -$n : $n);
    }
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$records = new Value(T_ARR);
$x = 1;
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $records->items[] = record($i, $x);
}
$text = '';
write($records, $text);
$doc = (new Parser($text))->value();
$active = $score = $tags = $names = $notes = 0;
foreach ($doc->items as $r) {
    if ($r->field('active')->n) {
        $active++;
        $score += $r->field('score')->n;
    }
    $tags += count($r->field('tags')->items);
    $names += strlen($r->field('name')->s);
    $pos = $r->field('pos');
    $score += $pos->field('x')->n * $pos->field('y')->n % 7;
    $note = $r->field('note');
    if ($note !== null) $notes += strlen($note->s);
}
$again = '';
write($doc, $again);
echo strlen($text), ' ', strlen($again), ' ', count($doc->items), ' ', $active, ' ', $score, ' ', $tags, ' ', $names, ' ', $notes, "\n";
