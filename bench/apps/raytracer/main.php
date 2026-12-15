<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// raytracer in PHP, written as main.dovy is: a small vector class,
// spheres, one scene.

final class Vec {
    public function __construct(public float $x, public float $y, public float $z) {}
    public function add(Vec $o): Vec { return new Vec($this->x + $o->x, $this->y + $o->y, $this->z + $o->z); }
    public function sub(Vec $o): Vec { return new Vec($this->x - $o->x, $this->y - $o->y, $this->z - $o->z); }
    public function mul(float $k): Vec { return new Vec($this->x * $k, $this->y * $k, $this->z * $k); }
    public function dot(Vec $o): float { return $this->x * $o->x + $this->y * $o->y + $this->z * $o->z; }
    public function unit(): Vec { return $this->mul(1.0 / sqrt($this->dot($this))); }
}

final class Sphere {
    public function __construct(public Vec $center, public float $radius, public Vec $color, public float $mirror) {}

    // How far along the ray the sphere is met, or -1.
    public function hit(Vec $origin, Vec $dir): float {
        $oc = $origin->sub($this->center);
        $b = $oc->dot($dir);
        $c = $oc->dot($oc) - $this->radius * $this->radius;
        $disc = $b * $b - $c;
        if ($disc < 0.0) return -1.0;
        $root = sqrt($disc);
        $near = -$b - $root;
        if ($near > 0.000001) return $near;
        $far = -$b + $root;
        return $far > 0.000001 ? $far : -1.0;
    }
}

final class Scene {
    public function __construct(public array $spheres, public Vec $light) {}

    public function trace(Vec $origin, Vec $dir, int $depth): Vec {
        $best = -1.0;
        $found = null;
        foreach ($this->spheres as $s) {
            $t = $s->hit($origin, $dir);
            if ($t > 0.0 && ($best < 0.0 || $t < $best)) {
                $best = $t;
                $found = $s;
            }
        }
        if ($found === null) return $this->sky($dir);
        $s = $found;
        $point = $origin->add($dir->mul($best));
        $normal = $point->sub($s->center)->unit();
        $diffuse = $normal->dot($this->light);
        if ($diffuse < 0.0 || $this->shadowed($point)) $diffuse = 0.0;
        $own = $s->color->mul(0.15 + 0.85 * $diffuse);
        if ($s->mirror == 0.0 || $depth >= 4) return $own;
        $bounce = $dir->sub($normal->mul(2.0 * $dir->dot($normal)));
        return $own->mul(1.0 - $s->mirror)->add($this->trace($point, $bounce, $depth + 1)->mul($s->mirror));
    }

    public function shadowed(Vec $point): bool {
        foreach ($this->spheres as $s) {
            if ($s->hit($point, $this->light) > 0.0) return true;
        }
        return false;
    }

    public function sky(Vec $dir): Vec {
        $t = 0.5 * ($dir->y + 1.0);
        return (new Vec(1.0, 1.0, 1.0))->mul(1.0 - $t)->add((new Vec(0.5, 0.7, 1.0))->mul($t));
    }
}

function scene(): Scene {
    $spheres = [new Sphere(new Vec(0.0, -1000.0, 0.0), 1000.0, new Vec(0.8, 0.8, 0.8), 0.25)];
    $x = 1;
    for ($i = 0; $i < 10; $i++) {
        $x = $x * 48271 % 2147483647;
        $red = ($x % 100) / 100.0;
        $green = (intdiv($x, 100) % 100) / 100.0;
        $blue = (intdiv($x, 10000) % 100) / 100.0;
        $radius = 0.3 + (intdiv($x, 1000000) % 30) / 100.0;
        $center = new Vec(($i % 5) * 1.5 - 3.0, $radius, intdiv($i, 5) * 2.0 + 1.0);
        $mirror = $i % 3 === 0 ? 0.6 : 0.0;
        $spheres[] = new Sphere($center, $radius, new Vec($red, $green, $blue), $mirror);
    }
    return new Scene($spheres, (new Vec(-0.5, 1.0, -0.6))->unit());
}

// Not clamp(): PHP 8.6 has a built-in clamp() of its own.
function clamp_unit(float $v): float { return $v < 0.0 ? 0.0 : ($v > 1.0 ? 1.0 : $v); }

$n = $argc > 1 ? (int)$argv[1] : 100;
$world = scene();
$eye = new Vec(0.0, 1.5, -5.0);
$size = (float)$n;
$red = 0.0;
$green = 0.0;
$blue = 0.0;
for ($py = 0; $py < $n; $py++) {
    for ($px = 0; $px < $n; $px++) {
        $color = new Vec(0.0, 0.0, 0.0);
        for ($sub = 0; $sub < 4; $sub++) {
            $dx = ($px + 0.25 + 0.5 * ($sub % 2)) / $size - 0.5;
            $dy = 0.5 - ($py + 0.25 + 0.5 * intdiv($sub, 2)) / $size;
            $color = $color->add($world->trace($eye, (new Vec($dx, $dy - 0.1, 1.0))->unit(), 0));
        }
        $red += clamp_unit($color->x * 0.25);
        $green += clamp_unit($color->y * 0.25);
        $blue += clamp_unit($color->z * 0.25);
    }
}
ini_set('precision', '17');
echo $red, ' ', $green, ' ', $blue, "\n";
