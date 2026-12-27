# 5. Short versions

## 5.1

{table}

- **A class has one superclass at most.** To combine several parts, use traits and delegation.
- **There is no `interface` and no `abstract`.** A `trait` is both.

## 5.3

A trait can hold fields, like an abstract class in other languages.

{example}

The type passes the trait's arguments after its name. The fields become part of the type, so reading them costs nothing more. A value can implement such a trait too.

## When two parents supply the same member

- A type that gets the same method from two parents must say which one it wants, with `override`.
- Inside it, `super<Greeter>.greet()` calls the one of the trait `Greeter`.
- A more specific version wins alone: if `B` extends `A` and replaces its method, `B`'s is used.

{example}

The order in which you list the parents never matters.

## 5.6

{example}

- A class can be extended only if it is `open`, and a method replaced only if it is `open` too.
- A class has one superclass at most, and any number of traits.
- Values and enums cannot be extended.

## 5.7

{table}

`class C : A(), B()` with two classes does not compile: use traits, or give `C` one field for each part and delegate to it.
