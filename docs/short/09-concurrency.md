# Concurrency: fibers, threads and shared state. Short versions

## Intro

A Dovy program does many things at once with **fibers**: very light tasks, which you can have by the hundred thousand.

Write ordinary code. When it waits for a file or for the network, only its fiber waits, and the others go on.
