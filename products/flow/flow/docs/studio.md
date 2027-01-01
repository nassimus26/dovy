# Make flows in the browser

The `dovyflow_studio` package adds an editor to the [web pages](web.md) of your flows. People drag steps onto a drawing, join them with lines, try the flow, and publish it. Your program is not built or started again.

They may also write a whole flow, or one step, as a Dovy script.

## Add it to your program

```dovy
import dovyflow.{Flows}
import dovyflow_studio.{Field, Service, Store, studioOf, studioPages, task}
import security.{Rule}

let studio = studioOf(
    services = [Service("shop", "https://shop.example.com/api", ["Authorization": "Bearer $key"])],
    databases = [Store("reports") { Ok(reports.database()) }],
    tasks = [task("send_mail", [Field("to"), Field("text", kind = "long")]) { run, form ->
        mail(form["to"] ?? "", form["text"] ?? "")
    }],
)
let pages = studioPages(studio, look = Rule.signedIn(), change = Rule.withRole("ops")) {
    Flows(pool.database(), [sales()], maker = studio.maker())
}
```

- `studioPages` takes the place of `flowPages`. It has the same pages, with **New flow** and **Made here** in the menu.
- Give `maker = studio.maker()` to the `Flows` that runs the flows too. All programs on the same database then run what is published.
- People see the names of your services and databases, never an address or a secret.
- To look at it first, run `dovy run` in [`products/db/examples/flows`](../../../db/examples/flows/src/main.dovy) and open `http://127.0.0.1:8080`.

## The steps

| Step | What it does |
|---|---|
| Service call | Calls a path of one of your `services` |
| Database query | Runs one SQL statement on one of your `databases` |
| Your tasks | Runs a function of your program, with a form for its fields |
| Question | Waits until a person says yes |
| Dovy script | Runs a few lines of Dovy |
| Your programs | Runs a text in Python, a shell or another program of the server; [off by default](#programs-of-the-server) |

Each step also has: when it runs, once for each item of a list, a condition, how many tries, and a time limit.

## Use the result of another step

Write its name in `{{ }}`. The step must come before this one on the drawing.

```text
/orders?shop={{ item }}
insert into totals (day, amount) values ({{ at }}, {{ orders.total }})
Send {{ total * 2 }} euros?
```

- `input` is what the run was given, `item` the item of a list, `at` and `since` the times the run covers.
- A value never becomes part of a statement: the database is given it beside the text. In a path or in JSON it is escaped.

## Try, publish, go back

- **Save** makes a version. It changes nothing that runs.
- **Try it** saves, then runs the version once. The drawing shows each step with its state and result. The steps do their work for real: a mail is sent.
- **Publish** makes a version live. New runs start with it; a run that has started ends with the version it began with.
- **Versions** lists them all. Publish an older one to go back.

When two people change the same flow, the second to save is told, and nothing is lost.

## The script of a drawing

Beside the drawing stands the script that does the same: the same steps, in the same order, with the same settings. It changes as you draw, and what is new is marked.

- **Script** folds it away, to have more room for the drawing.
- **Open the code editor** goes on in the script. The drawing stays in its place beside it, and follows what you write.
- **Draw** goes back. A drawing has no place for comments or a loop that makes steps: you are told what would go, and the script stays in a version. If you change nothing in the drawing, **Script** gives you the same text again.

## Take a flow to another Dovy-Flow

**Export** saves the version you see as a file, `NAME.flow.json`. Give it to someone, or keep it with your code. **Import** opens such a file, in **New flow** or in **Made here**; you can also drop it on an empty drawing.

- An imported flow is a new version that nothing runs until someone publishes it. It needs the same rights as writing it.
- When there is a flow with this name, you choose: its next version, or another name.
- The file names services, databases, tasks and programs, never their addresses or keys. The page tells you which of them the other program does not have.
- A step that seems to hold a password or a key stops the export. This finds the usual forms, not all of them: keep secrets in your program.

## A flow as a script

Press **Script** to write the flow. The script runs once when you save it, and makes the steps. The drawing beside it follows as you type.

```dovy
import flow

const SHOPS: List<String> = ["paris", "lyon", "nice"]

fun read(shop: String): Any = flow.get("shop", "/sales?shop=$shop")

for shop in SHOPS {
    flow.step(shop, "read").with(shop)
}

fun add(): Any {
    var sum = 0
    for shop in SHOPS {
        sum += flow.result(shop).amount
    }
    return sum
}

flow.step("total", "add").after(SHOPS)
```

<details>
<summary>Read more: what a script can call</summary>

| Call | What it does |
|---|---|
| `flow.step(name, function)` | Makes a step that runs a function of the script |
| `flow.ask(name, question)` | Makes a step that waits for a person |
| `flow.script(name, text)`, `flow.program(name, program, text)` | Makes a step from a script of its own, or a text for a program of the server |
| `.after(step)` | Runs after it; also takes a name or a list |
| `.with(value)` | Gives the function a value |
| `.each(step)` | Runs after it, once for each item of its list |
| `.tries(n)`, `.within(seconds)`, `.whenever(state)`, `.onlyIf(expression)`, `.by(role)` | Tries, time limit, when it runs, a condition, who answers |
| `flow.get(service, path)`, `flow.send(service, method, path, body)` | Calls a service |
| `flow.query(database, statement, values)` | Runs a statement, with a value for each `?` |
| `flow.task(name, fields)` | Runs one of your tasks |
| `flow.result(step)`, `flow.input()`, `flow.at()`, `flow.since()` | What the run has so far |
| `flow.find(step)` | Its result, or `null` when it has none |
| `flow.text(value)`, `flow.json(value)`, `flow.part(value)` | The value as text, as JSON, or as a part of a path |

The rows from `flow.get` on work in functions that a step runs, not while the flow is made.

</details>

## Who may do what

| Right | Who has it, unless you say otherwise |
|---|---|
| `draw`: make and change flows of steps | The role `flow-author` |
| `write`: Dovy scripts | The role `flow-scripter` |
| `command`: programs of the server | The role `flow-commander` |
| `publish`: decide what runs | The same as `draw` |

- `reads` and `changes` then decide [flow by flow](web.md#who-may-see-and-change-each-flow).
- With `twoPeople = true`, a version is published by someone else than who saved it.
- Someone without `write` can't save, try or publish a flow that has a script, whoever wrote it. The same holds for `command`.

## What steps can reach

- **Service calls** go to the addresses you gave, and nowhere else. A redirect is not followed.
- **Queries** have the rights of the database user you opened `Store` with. Give it one that can do only what these flows need.
- **Dovy scripts** reach only your services, databases and tasks. They can't open a file or a connection. Their time and memory are limited: `studioOf(limits = Limits(time = 1min))`.

### Programs of the server

A shell or Python has no such limits. It can read files, reach the network and do all that the user your program runs as can do. So there is none until you add it:

```dovy
runners = [Runner("Python", ["python3", "-c"])]
```

Give the role `flow-commander` only to people you would give a login on that machine. It reads `input` and `results` as JSON from its standard input, and the last line it prints is its result.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../../LICENSE-DOCS), like Dovy's specification and documentation.
