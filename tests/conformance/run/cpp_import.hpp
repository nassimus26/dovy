// A C++ header for `import cpp` (chapter 15.6): classes with
// constructors, methods, static functions and a destructor, standard
// strings and vectors, and what C++ throws.
#pragma once
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

namespace geo {

inline int &deleted() {
    static int n = 0;
    return n;
}

class Rect {
public:
    Rect(double w, double h) : w_(w), h_(h) {}
    ~Rect() { deleted()++; }
    double area() const { return w_ * h_; }
    std::string name() const { return "rect"; }
    void scale(double k) {
        w_ *= k;
        h_ *= k;
    }
    bool bigger(const Rect &other) const { return area() > other.area(); }
    bool same(const Rect *other) const { return other != nullptr && other->area() == area(); }
    static Rect square(double s) { return Rect(s, s); }
    static std::unique_ptr<Rect> boxed(double s) { return std::make_unique<Rect>(s, 1); }
    Rect operator+(const Rect &o) const { return Rect(w_ + o.w_, h_ + o.h_); }

private:
    double w_, h_;
};

struct Words {
    std::vector<std::string> items;
    void add(const std::string &w) { items.push_back(w); }
    std::vector<std::string> all() const { return items; }
    std::size_t count() const { return items.size(); }
    bool empty() const { return items.empty(); }
};

inline int deletedCount() { return deleted(); }
inline int add(int a, int b) { return a + b; }
inline std::vector<long> doubled(const std::vector<int> &xs) {
    std::vector<long> out;
    for (int x : xs) out.push_back(x * 2L);
    return out;
}
inline std::vector<float> halves(std::vector<double> xs) {
    std::vector<float> out;
    for (double x : xs) out.push_back(float(x / 2));
    return out;
}
inline std::string greet(const char *who) { return std::string("hello ") + who; }
inline const char *motto() { return "small and safe"; }
inline std::string join(const std::vector<std::string> &xs, const std::string &sep) {
    std::string out;
    for (std::size_t i = 0; i < xs.size(); i++) {
        if (i) out += sep;
        out += xs[i];
    }
    return out;
}
inline std::vector<std::string> split(const std::string &s) {
    std::vector<std::string> out(1);
    for (char c : s) {
        if (c == ' ') out.emplace_back();
        else out.back() += c;
    }
    return out;
}
inline int checked(int x) {
    if (x < 0) throw std::invalid_argument("negative " + std::to_string(x));
    return x;
}
inline void raw() { throw 7; }
template <class T> T twice(T x) { return x + x; }
inline void fill(int *out) { *out = 1; }

}
