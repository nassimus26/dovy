# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Integers that outgrow 64 bits: factorials, powers, Fibonacci numbers,
# and floor division and modulo of negative big numbers.


def factorial(n):
    r = 1
    for i in range(2, n + 1):
        r *= i
    return r


def fib(n):
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + b
    return a


print(factorial(25))
print(2**100, sum(int(d) for d in str(2**100)))
print(fib(100))
big = -(10**20)
print(big // 7, big % 7, (10**20) // -7, (10**20) % -7)
print(factorial(30) // factorial(28), factorial(20) < 2**63)
