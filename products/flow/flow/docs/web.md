# Web pages

The `dovyflow_web` package shows your [flows](flows.md) in a browser: their runs, the graph of each, results, errors and logs, with buttons to start, cancel, restart, backfill and approve.

```dovy
import dovyflow.{Flows}
import dovyflow_web.{flowPages}
import http.{Server}
import security.{Rule, Security}

let pages = flowPages(look = Rule.signedIn(), change = Rule.withRole("ops"), at = "/flows") {
    Flows(pool.database(), [sales()])
}
Server(port = 8080).serveUntilShutdown(Security([sessions.authenticator()]).protect(pages))?
```

- `look` says who may read the pages, `change` who may press the buttons, with the [rules](../../../../docs/11-application-services.md) of the `security` package. Without them the pages are closed to all but those with the role `flow-operator`.
- `at` is where the pages are, beside the other routes of your program.
- The last argument makes a `Flows` for each request, with the flows people may start.

They run in your program or in another one on the same database, and through [any of several instances](service.md#the-pages). To try them on your own machine, use `Rule.public()` for both and `Server(host = "127.0.0.1", port = 8080)`: without `host`, the server also answers other machines.

To let people make flows in these pages too, see [Make flows in the browser](studio.md).

## Who may see and change each flow

Two more functions decide flow by flow:

```dovy
let pages = flowPages(
    look = Rule.signedIn(),
    change = Rule.signedIn(),
    reads = { who, flow -> flow != "wages" or (who?.hasRole("hr") ?? false) },
    changes = { who, flow -> who?.hasRole("$flow-owner") ?? false },
) {
    Flows(pool.database(), [sales()])
}
```

- A flow that someone may not read does not exist for them: no page names it, and its address answers "not found".
- The buttons are shown only to those who may press them, and the server checks again.
- Only someone with the `role` of an [approval](flows.md#ask-a-person) can answer it.
- The page of a flow says who started, canceled, restarted, paused or answered what, and when.

## What they show

| Page | What is on it |
|---|---|
| Overview | How much runs, waits, failed and succeeded; the questions that wait for an answer; each flow with its next run and a chart of its last 25 runs; the latest runs, and who did what |
| A flow | Its next run and usual time, each step of the last runs in a grid under how long they took, the runs, what starts it, who did what, and a form for past dates |
| A run | The question a step asks, the graph, each step with when it ran and its result or error, failed attempts, and the log. Click a step to see it alone |

The pages bring themselves up to date, and long lists are cut into pages. They are dark, and a button at the bottom left makes them light, which your browser remembers. On a phone they fit its width. The buttons are plain forms, which a page of another site cannot press. Times are in UTC.

## Try it

The example [`products/db/examples/flows`](../../../db/examples/flows/src/main.dovy) adds up the sales of each day, then asks before it gives a bonus. It uses an embedded Dovy-DB, so nothing has to be installed. Run `dovy run` in its directory and open `http://127.0.0.1:8080`.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../../LICENSE-DOCS), like Dovy's specification and documentation.
