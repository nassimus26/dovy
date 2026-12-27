// A C++ header for `import cpp` (chapter 15.6): a class with operators.
#pragma once

struct Money {
    int cents;
    explicit Money(int cents) noexcept : cents(cents) {}
    Money operator+(const Money &o) const noexcept { return Money(cents + o.cents); }
    Money operator-() const noexcept { return Money(-cents); }
    bool operator==(const Money &o) const noexcept { return cents == o.cents; }
    bool operator<(const Money &o) const noexcept { return cents < o.cents; }
    int operator[](int i) const noexcept { return i == 0 ? cents / 100 : cents % 100; }
};
