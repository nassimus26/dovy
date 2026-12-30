# Make your product join a transaction. Short versions

## Intro

A transaction of Dovy-DB can include work in another product: PostgreSQL, MySQL, or yours. Everything is saved, or nothing.

## Use a participant

Register its address once with `create participant`. Then give it work with `join_transaction` before you commit.

## Write a participant

Answer four calls over HTTPS, and keep the work on disk between the first and the last. The example in Python has about 150 lines.

## Test it

`dovy-join-check` runs 23 checks against your product, a crash included, and names each rule that is broken.
