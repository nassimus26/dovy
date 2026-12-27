// A C++ header for `import cpp` (chapter 15.6): operators as
// named methods, `std::unique_ptr` given to C++, namespaces as packages, and
// `std::map` and `std::unordered_map`.
#pragma once
#include <map>
#include <memory>
#include <stdexcept>
#include <string>
#include <unordered_map>
#include <vector>

namespace geo {

enum class Measure { Metre = 1, Foot = 2 };

struct Vec {
    double x, y;
    Vec(double x, double y) : x(x), y(y) {}
    Vec operator+(const Vec &o) const { return Vec(x + o.x, y + o.y); }
    Vec operator-() const { return Vec(-x, -y); }
    Vec operator*(double k) const { return Vec(x * k, y * k); }
    bool operator==(const Vec &o) const { return x == o.x && y == o.y; }
    bool operator<(const Vec &o) const { return x * x + y * y < o.x * o.x + o.y * o.y; }
    double operator[](int i) const {
        if (i < 0 || i > 1) throw std::out_of_range("a Vec has 2 coordinates");
        return i == 0 ? x : y;
    }
    Vec &operator+=(const Vec &o) { x += o.x; y += o.y; return *this; }
    friend Vec operator-(const Vec &a, const Vec &b) { return Vec(a.x - b.x, a.y - b.y); }
};

// Free operator, outside the class.
inline Vec operator/(const Vec &v, double k) { return Vec(v.x / k, v.y / k); }
inline Vec operator*(double k, const Vec &v) { return v * k; }

struct Point { int x = 0; int y = 0; int sum() const { return x + y + 7; } };
inline int area(int w, int h) { return w * h; }

class Shape {
public:
    explicit Shape(std::string n) : name_(std::move(n)) {}
    virtual ~Shape() = default;
    std::string name() const { return name_; }
private:
    std::string name_;
};

// A box C++ owns its shapes in: `std::unique_ptr` given to it.
class Box {
public:
    void put(std::unique_ptr<Shape> s) { shapes_.push_back(std::move(s)); }
    void putMoved(std::unique_ptr<Shape> &&s) { shapes_.push_back(std::move(s)); }
    int count() const { return (int)shapes_.size(); }
    std::string names() const {
        std::string out;
        for (auto &s : shapes_) out += (out.empty() ? "" : ",") + s->name();
        return out;
    }
    std::unique_ptr<Shape> takeLast() {
        auto s = std::move(shapes_.back());
        shapes_.pop_back();
        return s;
    }
private:
    std::vector<std::unique_ptr<Shape>> shapes_;
};

inline std::shared_ptr<Shape> sharedShape(std::string n) { return std::make_shared<Shape>(n); }

// Maps.
inline std::map<std::string, int> counts(const std::vector<std::string> &words) {
    std::map<std::string, int> m;
    for (auto &w : words) m[w]++;
    return m;
}
inline int total(const std::map<std::string, int> &m) {
    int t = 0;
    for (auto &e : m) t += e.second;
    return t;
}
inline std::map<int, Vec> corners() { return {{1, Vec(0, 0)}, {2, Vec(1, 1)}}; }
inline double sumX(const std::unordered_map<int, Vec> &m) {
    double s = 0;
    for (auto &e : m) s += e.second.x;
    return s;
}
inline std::map<Measure, bool> metric() { return {{Measure::Metre, true}, {Measure::Foot, false}}; }

namespace detail {
struct Point {
    double r = 1.5;
    double radius() const { return r; }
    std::string show() const noexcept { return "a point of C++"; }
};
inline int area(int side) { return side * side; }
} // namespace detail

} // namespace geo
