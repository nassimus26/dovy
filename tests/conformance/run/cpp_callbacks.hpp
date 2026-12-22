// A C++ header for `import cpp` (chapter 15.6): `std::function`
// parameters, called during the call or kept for later, virtual functions
// a Dovy function overrides, and `dynamic_cast` down from a base class.
#pragma once
#include <functional>
#include <memory>
#include <string>

namespace cb {

enum class Mood { Calm, Angry = 3 };

inline int applyTwice(const std::function<int(int)> &f, int x) { return f(f(x)); }
inline std::string greetAll(std::function<std::string(const std::string &, int)> f) {
    return f("ann", 1) + ", " + f("bob", 2);
}
inline double sum(std::function<double(double)> f, int n) {
    double t = 0;
    for (int i = 1; i <= n; i++) t += f(i);
    return t;
}
inline std::string moods(std::function<bool(Mood)> keep) {
    std::string out;
    if (keep(Mood::Calm)) out += "calm ";
    if (keep(Mood::Angry)) out += "angry";
    return out;
}

class Ticker {
public:
    void onTick(std::function<void(int)> f) { cb_ = std::move(f); }
    void tick(int n) {
        for (int i = 1; i <= n; i++)
            if (cb_) cb_(i);
    }
    void clear() { cb_ = nullptr; }
    bool holding() const { return bool(cb_); }

private:
    std::function<void(int)> cb_;
};

class Shape {
public:
    virtual ~Shape() {}
    virtual double area() const = 0;
    virtual std::string name() const { return "shape"; }
    virtual Mood mood() const { return Mood::Calm; }
    std::string describe() const { return name() + " of area " + std::to_string((int)area()); }
};

class Square : public Shape {
public:
    explicit Square(double s) : s_(s) {}
    double area() const override { return s_ * s_; }
    std::string name() const override { return "square"; }
    double side() const { return s_; }

private:
    double s_;
};

inline std::string report(const Shape &s) { return s.describe(); }
inline std::shared_ptr<Shape> makeSquare(double s) { return std::make_shared<Square>(s); }
inline int angry(const Shape &s) { return s.mood() == Mood::Angry ? 1 : 0; }

class Counter {
public:
    explicit Counter(int start) : n_(start) {}
    virtual ~Counter() {}
    virtual int step() { return 1; }
    virtual void reached(int n) {}
    int advance() {
        n_ += step();
        reached(n_);
        return n_;
    }

private:
    int n_;
};

}
