# The Dovy join protocol, version 1

Any product can take part in a transaction of Dovy-DB: its part is saved together with the rows, or not at all. This page is the contract between the two sides. To write a participant, start with the guide, [Make your product join](join-guide.md).

- **Dovy-DB** decides. It asks every participant, commits, and tells them.
- **A participant** is any product, or a small program beside it, that answers four calls over HTTPS.

## How a commit goes

1. The program works in Dovy-DB and names the participants. All share one transaction id.
2. At the commit, Dovy-DB sends `prepare` to every participant, one after the other in the order of their names. Each stores its part safely, hidden from readers, and answers `ready`.
3. When all are ready, Dovy-DB commits its rows together with the record of the transaction. **That commit is the decision.**
4. Dovy-DB sends `finish` to every participant, and repeats it until each has confirmed.

The order matters: two transactions over the same rows of two products then wait one behind the other, and never for each other. A participant that said `never-waits` is asked beside the others.

If one participant refuses, or gives no answer in 5 seconds, nothing is committed anywhere. The program gets the error `57P03` and can try again.

## The calls

Each call is a `POST` of a JSON object to `/dovy-join/v1/<name>`, answered with status 200 and a JSON object. The product may put its own path in front. Any other status means: not now, ask again.

| Call | Sent by | Body | Answer |
|---|---|---|---|
| `hello` | Dovy-DB or a tool | `{"database": "1f2e3d4c", "versions": [1]}` | `{"name": "warehouse", "version": 1, "options": ["work"]}`, with version 0 when none fits |
| `prepare` | Dovy-DB | `{"transaction": "dovy-...", "work": [...]}` | `{"state": "ready"}` or `{"state": "refused", "reason": "none left"}` |
| `finish` | Dovy-DB | `{"transaction": "dovy-...", "outcome": "commit"}` or `"abort"` | `{"state": "done"}` or `{"state": "different", "reason": "..."}` |
| `batch` | Dovy-DB, when the participant offers it | `{"prepares": [...], "finishes": [...]}`, each as the body of that call | `{"prepares": [...], "finishes": [...]}`, the answers in the same order |
| `list` | Dovy-DB | `{"database": "1f2e3d4c"}` | `{"transactions": [{"transaction": "dovy-...", "seconds": 12}]}` |
| `outcome` | a participant, to Dovy-DB | `{"transaction": "dovy-..."}` | `{"outcome": "commit"}`, `"abort"` or `"undecided"` |

- **`options`**: `work` means that it takes work. `never-waits` means that its `prepare` never waits for another transaction, as it would for a locked row. `batch` means that it takes several calls in one, which saves time when many transactions commit at once.
- **In a `batch`**, each part is done as if it came alone, beside the others: one that is refused changes nothing for the rest. What a single call answers with another status than 200 has the state `later` here. Dovy-DB puts prepares together only for a participant that never waits.
- **The transaction id** is `dovy-`, the database's own name, and more: at most 64 characters, small letters, digits and `-`. Each participant gets another one for the same transaction, so two of them may store their parts in the same product.
- **`work`** is a list. Each element is what the program gave, in any shape the participant understands.
- **An empty `work`** means that the program prepared the part itself, under the transaction id. The participant answers whether it is there.
- **`seconds`** says for how long the part has been prepared.
- **Unknown fields** are ignored, on both sides.

## What a participant promises

1. After `ready`, it keeps the part through its own crash, and can always commit it.
2. It never decides alone. It waits for `finish`, or asks `outcome`.
3. The same call twice gives the same answer and does the work once. A `prepare` that comes again after the commit is answered `ready` and does nothing.
4. An abort for a transaction it does not know is answered with `done`.
5. Readers do not see a prepared part.
6. `list` names every part that is prepared and not finished.

`different` is for one case: somebody finished the part by hand, the other way. Dovy-DB then shows it to its administrator, and goes on asking until the participant answers `done` or a person closes the transaction.

## Signatures

Dovy-DB and the participant share a secret of 16 characters or more. Each call carries the header `Dovy-Join-Signature`:

```
t=1767034800,v1=<hex of HMAC-SHA256(secret, "1767034800\n/dovy-join/v1/prepare\n" + body)>
```

`t` is the time in seconds. The receiver refuses a call whose signature is wrong, or whose time is more than 300 seconds away from its own, with status 401.

The path is signed from `/dovy-join/` on, without a path of the product in front.

The answer carries the same header, with only the hex of `HMAC-SHA256(secret, <the call's signature header> + "\n" + body)`. So each side knows that the other has the secret, and an answer cannot be used for another call.

A participant is reached over HTTPS. Only one on the same machine may use `http://`.

## When something stops

| What stops | What happens |
|---|---|
| A participant, before `ready` | Nothing is committed anywhere |
| A participant, after `ready` | It is told again until it answers |
| Dovy-DB, before its commit | The parts are aborted: Dovy-DB asks each participant for its `list`, and aborts what it does not know and has waited for 2 seconds, or 10 in a cluster |
| Dovy-DB, after its commit | It tells every participant when it is back, or another server of the cluster does |
| The program | Nothing is committed anywhere |

While Dovy-DB is down, a prepared part waits, and may hold locks in its product.

A program that lost its connection during the commit asks for the outcome with the id: `select * from join_outcome('dovy-...')`. It can ask for 24 hours.

## What it does not promise

Someone who reads two products may see one side a moment before the other. They agree in the end, but do not change in the same instant.

## Versions

The version is in the path. A change that an old participant could not ignore gets a new number, and `hello` finds the newest one that both sides know.
