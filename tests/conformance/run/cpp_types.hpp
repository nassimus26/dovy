// A C++ header for `import cpp` (chapter 15.6): enums, classes deriving
// from others, `std::shared_ptr`, and templates instantiated explicitly.
#pragma once
#include <memory>
#include <string>

namespace zoo {

enum class Diet { Plants, Meat = 5, Both };
enum Size { Small, Large };

class Animal {
public:
    virtual ~Animal() {}
    virtual std::string sound() const = 0;
    std::string describe() const { return name() + " says " + sound(); }
    virtual std::string name() const { return "an animal"; }
    virtual Diet diet() const { return Diet::Both; }
};

class Cat : public Animal {
public:
    std::string sound() const override { return "meow"; }
    std::string name() const override { return "a cat"; }
    Diet diet() const override { return Diet::Meat; }
    int lives() const { return 9; }
};

class Lion : public Cat {
public:
    std::string sound() const override { return "roar"; }
    Size size() const { return Large; }
};

inline std::string hear(const Animal &a) { return a.sound(); }
inline std::shared_ptr<Animal> adopt(bool big) {
    if (big) return std::make_shared<Lion>();
    return std::make_shared<Cat>();
}
inline long owners(const std::shared_ptr<Animal> &a) { return a.use_count(); }
inline std::shared_ptr<Cat> nobody() { return nullptr; }
inline std::string eats(Diet d) { return d == Diet::Plants ? "plants" : d == Diet::Meat ? "meat" : "both"; }
inline Diet strange() { return static_cast<Diet>(42); }

template <class T> class Box {
public:
    explicit Box(T v) : v_(v) {}
    T get() const { return v_; }
    void set(T v) { v_ = v; }

private:
    T v_;
};
template class Box<int>;
template class Box<std::string>;
using Label = Box<std::string>;

template <class T> T twice(T x) { return x + x; }
template int twice<int>(int);
template double twice<double>(double);
template <class T> T never(T x) { return x; }

}
