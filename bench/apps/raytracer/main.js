// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// raytracer in JavaScript, written as main.dovy is: a small vector class,
// spheres, one scene.

class Vec {
    constructor(x, y, z) { this.x = x; this.y = y; this.z = z; }
    add(o) { return new Vec(this.x + o.x, this.y + o.y, this.z + o.z); }
    sub(o) { return new Vec(this.x - o.x, this.y - o.y, this.z - o.z); }
    mul(k) { return new Vec(this.x * k, this.y * k, this.z * k); }
    dot(o) { return this.x * o.x + this.y * o.y + this.z * o.z; }
    unit() { return this.mul(1.0 / Math.sqrt(this.dot(this))); }
}

class Sphere {
    constructor(center, radius, color, mirror) {
        this.center = center;
        this.radius = radius;
        this.color = color;
        this.mirror = mirror;
    }

    // How far along the ray the sphere is met, or -1.
    hit(origin, dir) {
        const oc = origin.sub(this.center);
        const b = oc.dot(dir);
        const c = oc.dot(oc) - this.radius * this.radius;
        const disc = b * b - c;
        if (disc < 0.0) return -1.0;
        const root = Math.sqrt(disc);
        const near = -b - root;
        if (near > 0.000001) return near;
        const far = -b + root;
        return far > 0.000001 ? far : -1.0;
    }
}

class Scene {
    constructor(spheres, light) { this.spheres = spheres; this.light = light; }

    trace(origin, dir, depth) {
        let best = -1.0, found = null;
        for (const s of this.spheres) {
            const t = s.hit(origin, dir);
            if (t > 0.0 && (best < 0.0 || t < best)) {
                best = t;
                found = s;
            }
        }
        if (found === null) return this.sky(dir);
        const s = found;
        const point = origin.add(dir.mul(best));
        const normal = point.sub(s.center).unit();
        let diffuse = normal.dot(this.light);
        if (diffuse < 0.0 || this.shadowed(point)) diffuse = 0.0;
        const own = s.color.mul(0.15 + 0.85 * diffuse);
        if (s.mirror === 0.0 || depth >= 4) return own;
        const bounce = dir.sub(normal.mul(2.0 * dir.dot(normal)));
        return own.mul(1.0 - s.mirror).add(this.trace(point, bounce, depth + 1).mul(s.mirror));
    }

    shadowed(point) {
        for (const s of this.spheres) {
            if (s.hit(point, this.light) > 0.0) return true;
        }
        return false;
    }

    sky(dir) {
        const t = 0.5 * (dir.y + 1.0);
        return new Vec(1.0, 1.0, 1.0).mul(1.0 - t).add(new Vec(0.5, 0.7, 1.0).mul(t));
    }
}

function scene() {
    const spheres = [new Sphere(new Vec(0.0, -1000.0, 0.0), 1000.0, new Vec(0.8, 0.8, 0.8), 0.25)];
    let x = 1;
    const div = (p, q) => Math.floor(p / q);
    for (let i = 0; i < 10; i++) {
        x = x * 48271 % 2147483647;
        const red = (x % 100) / 100.0;
        const green = (div(x, 100) % 100) / 100.0;
        const blue = (div(x, 10000) % 100) / 100.0;
        const radius = 0.3 + (div(x, 1000000) % 30) / 100.0;
        const center = new Vec((i % 5) * 1.5 - 3.0, radius, div(i, 5) * 2.0 + 1.0);
        const mirror = i % 3 === 0 ? 0.6 : 0.0;
        spheres.push(new Sphere(center, radius, new Vec(red, green, blue), mirror));
    }
    return new Scene(spheres, new Vec(-0.5, 1.0, -0.6).unit());
}

const clamp = (v) => (v < 0.0 ? 0.0 : v > 1.0 ? 1.0 : v);

const n = process.argv.length > 2 ? parseInt(process.argv[2]) : 100;
const world = scene();
const eye = new Vec(0.0, 1.5, -5.0);
let red = 0.0, green = 0.0, blue = 0.0;
for (let py = 0; py < n; py++) {
    for (let px = 0; px < n; px++) {
        let color = new Vec(0.0, 0.0, 0.0);
        for (let sub = 0; sub < 4; sub++) {
            const dx = (px + 0.25 + 0.5 * (sub % 2)) / n - 0.5;
            const dy = 0.5 - (py + 0.25 + 0.5 * (sub >> 1)) / n;
            color = color.add(world.trace(eye, new Vec(dx, dy - 0.1, 1.0).unit(), 0));
        }
        red += clamp(color.x * 0.25);
        green += clamp(color.y * 0.25);
        blue += clamp(color.z * 0.25);
    }
}
console.log(`${red} ${green} ${blue}`);
