# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# raytracer in Python, written as main.dovy is: a small vector class with
# operators, spheres, one scene.

import math
import sys


class Vec:
    __slots__ = ("x", "y", "z")

    def __init__(self, x, y, z):
        self.x = x
        self.y = y
        self.z = z

    def __add__(self, o):
        return Vec(self.x + o.x, self.y + o.y, self.z + o.z)

    def __sub__(self, o):
        return Vec(self.x - o.x, self.y - o.y, self.z - o.z)

    def __mul__(self, k):
        return Vec(self.x * k, self.y * k, self.z * k)

    def dot(self, o):
        return self.x * o.x + self.y * o.y + self.z * o.z

    def unit(self):
        return self * (1.0 / math.sqrt(self.dot(self)))


class Sphere:
    def __init__(self, center, radius, color, mirror):
        self.center = center
        self.radius = radius
        self.color = color
        self.mirror = mirror

    def hit(self, origin, dir):
        """How far along the ray the sphere is met, or -1."""
        oc = origin - self.center
        b = oc.dot(dir)
        c = oc.dot(oc) - self.radius * self.radius
        disc = b * b - c
        if disc < 0.0:
            return -1.0
        root = math.sqrt(disc)
        near = -b - root
        if near > 0.000001:
            return near
        far = -b + root
        return far if far > 0.000001 else -1.0


class Scene:
    def __init__(self, spheres, light):
        self.spheres = spheres
        self.light = light

    def trace(self, origin, dir, depth):
        best = -1.0
        found = None
        for s in self.spheres:
            t = s.hit(origin, dir)
            if t > 0.0 and (best < 0.0 or t < best):
                best = t
                found = s
        if found is None:
            return self.sky(dir)
        s = found
        point = origin + dir * best
        normal = (point - s.center).unit()
        diffuse = normal.dot(self.light)
        if diffuse < 0.0 or self.shadowed(point):
            diffuse = 0.0
        own = s.color * (0.15 + 0.85 * diffuse)
        if s.mirror == 0.0 or depth >= 4:
            return own
        bounce = dir - normal * (2.0 * dir.dot(normal))
        return own * (1.0 - s.mirror) + self.trace(point, bounce, depth + 1) * s.mirror

    def shadowed(self, point):
        for s in self.spheres:
            if s.hit(point, self.light) > 0.0:
                return True
        return False

    def sky(self, dir):
        t = 0.5 * (dir.y + 1.0)
        return Vec(1.0, 1.0, 1.0) * (1.0 - t) + Vec(0.5, 0.7, 1.0) * t


def scene():
    spheres = [Sphere(Vec(0.0, -1000.0, 0.0), 1000.0, Vec(0.8, 0.8, 0.8), 0.25)]
    x = 1
    for i in range(10):
        x = x * 48271 % 2147483647
        red = (x % 100) / 100.0
        green = (x // 100 % 100) / 100.0
        blue = (x // 10000 % 100) / 100.0
        radius = 0.3 + (x // 1000000 % 30) / 100.0
        center = Vec((i % 5) * 1.5 - 3.0, radius, (i // 5) * 2.0 + 1.0)
        mirror = 0.6 if i % 3 == 0 else 0.0
        spheres.append(Sphere(center, radius, Vec(red, green, blue), mirror))
    return Scene(spheres, Vec(-0.5, 1.0, -0.6).unit())


def clamp(v):
    return 0.0 if v < 0.0 else 1.0 if v > 1.0 else v


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 100
    world = scene()
    eye = Vec(0.0, 1.5, -5.0)
    size = float(n)
    red = green = blue = 0.0
    for py in range(n):
        for px in range(n):
            color = Vec(0.0, 0.0, 0.0)
            for sub in range(4):
                dx = (px + 0.25 + 0.5 * (sub % 2)) / size - 0.5
                dy = 0.5 - (py + 0.25 + 0.5 * (sub // 2)) / size
                color = color + world.trace(eye, Vec(dx, dy - 0.1, 1.0).unit(), 0)
            red += clamp(color.x * 0.25)
            green += clamp(color.y * 0.25)
            blue += clamp(color.z * 0.25)
    print(red, green, blue)


main()
