# Distributed systems. Short versions

## Intro

Run the same program on several machines, which share the work. Tasks, shared objects and channels are used as on one machine.

One thing changes: the network can fail, so each remote call returns a `Result`. You can test a whole cluster inside one program. Read [the concurrency guide](09-concurrency.md) first.
