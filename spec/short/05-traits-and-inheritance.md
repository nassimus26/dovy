# 5. Short versions

## 5.1

{table}

- **A class has one superclass at most.** To combine several parts, use traits and delegation.
- **There is no `interface` and no `abstract`.** A `trait` is both.

## 5.3

A trait can hold fields, like an abstract class in other languages.

```kotlin dovy
trait Entity(pub id: Int) {
    fun table(): String
    fun describe() = "${table()} number $id"
}

class Customer(id: Int, pub name: String) : Entity(id) {
    fun table() = "customer"
}

fun main() {
    print(Customer(7, "Ada").describe())
}
```

```text
customer number 7
```

The type passes the trait's arguments after its name. The fields become part of the type, so reading them costs nothing more. A value can implement such a trait too.

## When two parents supply the same member

- A type that gets the same method from two parents must say which one it wants, with `override`.
- Inside it, `super<Greeter>.greet()` calls the one of the trait `Greeter`.
- A more specific version wins alone: if `B` extends `A` and replaces its method, `B`'s is used.

```kotlin dovy
trait Swimmer {
    fun move() = "swims"
}

trait Walker {
    fun move() = "walks"
}

class Duck : Swimmer, Walker {
    override fun move() = super<Swimmer>.move() + " and " + super<Walker>.move()
}

fun main() {
    print("The duck ${Duck().move()}")
}
```

```text
The duck swims and walks
```

The order in which you list the parents never matters.

## 5.6

```kotlin dovy
open class Account(pub var balance: Int) {
    open fun fee(): Int = 2

    pub fun withdraw(amount: Int) {
        balance -= amount + fee()
    }
}

class PremiumAccount(balance: Int) : Account(balance) {
    override fun fee(): Int = 0
}

fun main() {
    for account in [Account(100), PremiumAccount(100)] {
        account.withdraw(10)
        print(account.balance)
    }
}
```

```text
88
90
```

- A class can be extended only if it is `open`, and a method replaced only if it is `open` too.
- A class has one superclass at most, and any number of traits.
- Values and enums cannot be extended.

## 5.7

{table}

`class C : A(), B()` with two classes does not compile: use traits, or give `C` one field for each part and delegate to it.
