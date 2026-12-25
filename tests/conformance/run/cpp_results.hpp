// A C++ header for `import cpp` (chapter 15.6): what a function throws
// as the `Err` of its result (a `noexcept` one gives its value),
// `std::optional`, `std::string_view`, and `std::vector`s of bound
// classes.
#pragma once
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

namespace res {

enum class Level { Low = 1, High = 2 };

struct Item {
    std::string name;
    int qty;
    Item(std::string n, int q) : name(std::move(n)), qty(q) {}
    std::string label() const noexcept { return name + " x" + std::to_string(qty); }
};

// Each C++ library has its own words for what `std::stoi` refuses.
inline int parse(const std::string &s) {
    try {
        return std::stoi(s);
    } catch (const std::invalid_argument &) {
        throw std::invalid_argument("stoi");
    }
}
inline int checked(int i) {
    if (i < 0) throw std::out_of_range("index " + std::to_string(i) + " is below zero");
    if (i > 9) throw 42;
    return i * 2;
}
inline int safe(int i) noexcept { return i + 1; }

inline std::size_t length(std::string_view s) noexcept { return s.size(); }
inline std::string_view first(std::string_view s) noexcept { return s.substr(0, s.find(' ')); }

inline std::optional<int> half(int n) noexcept { return n % 2 == 0 ? std::optional<int>(n / 2) : std::nullopt; }
inline std::string orDefault(std::optional<std::string> s) noexcept { return s ? *s : "default"; }
inline std::optional<Level> level(std::optional<int> n) noexcept {
    if (!n) return std::nullopt;
    return *n > 5 ? Level::High : Level::Low;
}
inline std::optional<double> ratio(double a, double b) noexcept { return b == 0 ? std::nullopt : std::optional<double>(a / b); }
inline std::optional<Item> find(const std::vector<Item> &items, const std::string &name) noexcept {
    for (const Item &i : items)
        if (i.name == name) return i;
    return std::nullopt;
}
inline std::string describe(std::optional<Item> i) noexcept { return i ? i->label() : "nothing"; }

inline std::vector<Item> stock() { return {Item("pen", 3), Item("ink", 1)}; }
inline int total(const std::vector<Item> &items) noexcept {
    int t = 0;
    for (const Item &i : items) t += i.qty;
    return t;
}
inline std::vector<std::shared_ptr<Item>> bump(const std::vector<std::shared_ptr<Item>> &items) noexcept {
    for (auto &i : items) i->qty += 10;
    return items;
}

}
