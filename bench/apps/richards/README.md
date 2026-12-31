# Richards

The kernel of a small operating system: six tasks of four kinds wait for
packets, pass them on, and run by priority. It measures calls that only the
running program can resolve, objects that change, and linked queues.

The benchmark is by Martin Richards (1981, in BCPL). These versions are
written afresh from its published description, and make the same moves: one
run queues 23246 packets and holds a task 9297 times.

Every language keeps the six tasks, the eight packets and their links. A link
is a pointer, a reference or a number, whichever is best there. What a task
does is behind an interface, a function pointer or a function value.
