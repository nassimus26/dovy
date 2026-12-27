# Thread-safe collections. Short versions

## Intro

An ordinary `List` or `Map` is a value: each fiber has its own. That is enough for most programs.

When many fibers must change **the same** collection, use one from the `sync` package. This page helps you choose.
