# 29. Short versions

## Intro

Run one program on many machines. Tasks, objects and channels work between machines as they do inside one, and a failure of the network always appears in the type of the result.

## 29.1

- All the machines run the same program. Each running copy is a **node**.
- You call another node almost as you call a function, but the answer is a `Result`, because the network can fail.
- Only data travels. An object, a lock or a pointer never leaves its machine.

## 29.2

**Use a private network that you trust:** the nodes do not encrypt or authenticate their messages yet.

`cluster.join()` makes your program a node of the cluster. `cluster.nodes()` lists the nodes, and `cluster.any` picks one.

The settings will come from `dovy.toml`, which is not read for this yet:

{example}

## 29.3

| Can travel | Cannot travel |
|---|---|
| Numbers, text, dates | Classes and shared objects |
| Values, enums and lists of these | Locks, open files, connections |
| The address of a remote object | Functions, and tensors on a GPU |

The compiler checks it, and names the field that cannot travel.

## 29.4

Run a block on another machine, and wait for its result:

{example}

A task started on another node belongs to your scope, as a local one does: when the scope ends, the task is asked to stop.

## 29.5

Publish a `shared class` object, and the other machines can call its methods:

{example}

The object stays on one machine. The others send it their calls.

## 29.6

Two errors are kept apart: what your method answered, and what the network did.

{example}

When the connection is lost, you may not know whether the call was done. Make it safe to repeat before you try again.

## 29.7

A channel can link two machines. If the reader is slow, the sender waits:

{example}

## 29.8

You can update the machines one after the other. The nodes compare their versions, and refuse to exchange data that the other would not understand.

## 29.9

Sometimes only one machine must do something, or all must agree on a value:

{example}

| Use | For |
|---|---|
| `lease` | One owner at a time |
| `leadership` | Choosing a leader |
| `Replicated` | The same state on several machines |

## 29.10

`distributed()` shares a large computation between the machines, with the same operations as on a list:

{example}

If a machine stops, only its part is computed again.

## Tensors and training on many machines

A tensor can be split between the GPUs of several machines, to train a model too large for one.

## 29.11

Requests are followed from one machine to the next, and so are stack traces. In a test, a whole cluster runs inside your program, with a simulated network:

{example}

## 29.12

Machines of different kinds can work together. A browser can call the cluster, but it does no work for it.

## 29.13

Goals, not measurements yet:

| Measure | Goal |
|---|---|
| Cost of a remote call, beside the network itself | 20 µs at most |
| Finding that a machine is lost | 2 seconds |

## 29.14

- A remote call never looks like a local one: it returns a `Result`.
- Code is never sent: each machine already has the program.
- A remote reference does not keep the object alive.
