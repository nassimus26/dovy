# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Closures, nonlocal counters, decorators, memoization, partial
# application and generators that keep state between values.


def counter(start):
    n = start

    def step(by=1):
        nonlocal n
        n += by
        return n

    return step


tick = counter(10)
print(tick(), tick(), tick(5))

calls = []


def logged(f):
    def wrapper(x):
        calls.append(f.__name__)
        return f(x)

    wrapper.__name__ = f.__name__
    return wrapper


@logged
def double(x):
    return x * 2


@logged
def square(x):
    return x * x


print(double(4), square(double(3)), calls)


def memoize(f):
    cache = {}

    def wrapper(n):
        if n not in cache:
            cache[n] = f(n)
        return cache[n]

    return wrapper


@memoize
def fib(n):
    return n if n < 2 else fib(n - 1) + fib(n - 2)


print(fib(60))


def power(base, exponent):
    return base**exponent


def partial(f, **fixed):
    return lambda *args: f(*args, **fixed)


cube = partial(power, exponent=3)
print([cube(x) for x in range(5)])

adders = [lambda x, k=k: x + k for k in range(3)]
print([add(10) for add in adders])


def running_mean():
    total = 0.0
    count = 0
    value = None
    while True:
        x = yield value
        total += x
        count += 1
        value = total / count


mean = running_mean()
next(mean)
print([mean.send(x) for x in [4, 8, 6, 2]])


def compose(*fs):
    def run(x):
        for f in reversed(fs):
            x = f(x)
        return x

    return run


print(compose(double, lambda x: x + 1)(4))
