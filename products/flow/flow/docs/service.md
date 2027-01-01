# From one program to several machines

The same flows run in two setups. Start with the first, and change to the second without touching the flows.

| | Inside your program | A service of its own |
|---|---|---|
| **For** | One program on one machine, and trying things | A company: no single machine may stop the work |
| **What runs the flows** | A fiber of your program | The same small program on two machines or more |
| **Where their state is** | A SQLite file | A database that keeps running without one of its machines |
| **When a machine stops** | The work waits, and goes on when the program starts again | The others go on with it |

The example [`products/db/examples/flow-service`](../../../db/examples/flow-service/service/src/main.dovy) has both, in three small packages: the flows, a shop that uses them, and the service.

## Inside your program

```dovy
let control = FlowControl()
async {
    os.awaitShutdown()
    control.stop()
}
async { Flows(database().orFail("the database"), flows(), control = control).run() }
```

Nothing more has to be installed. When the program stops, or its machine does, nothing is lost: a step that was cut runs again from its start, those that had ended do not. A schedule whose date passed meanwhile runs once for the last date, or for each one with `catchUp = true`.

## A service of its own

Put the flows and the functions they call in a package that your application and the service both use. The service runs them; the application only asks for runs:

```dovy
Flows(database()?, flows()).start(ordered(), order, key = "${order.id}")?
```

So a step is still a function of your application, compiled into the service too. When you change it, deploy the service again, one machine after the other. The key makes a request that is sent twice start one run.

Start the service on each machine, with the same database:

```bash
DATABASE='postgres://flow@db1:5432,db2:5432,db3:5432/flow' PASSWORD=... ./flow-service
```

**No instance leads the others.** Each starts scheduled runs, takes steps and serves the pages. A date starts one run and a step belongs to one instance, since they agree in the database.

### When something stops

| What stops | What happens |
|---|---|
| An instance, killed or cut off from the network | Another runs its steps again from their start, about 5 seconds later. What waited goes on at once |
| An instance you stop | It takes no more steps, lets its own end for as long as `run(grace = 8s)` says, and hands over what is left at once |
| A machine of the database | The instances connect to one that is left, and go on |
| The whole database | Everything waits, and goes on when it is back |

A step can so run twice. What it writes in the flows' database is still [written once](flows.md#do-something-exactly-once); give other services `run.run` and `run.step` as a key.

An instance says every 2 seconds or so that it lives. One that has said nothing for `lease`, 5 seconds unless `Flows(lease = ...)` says otherwise, has lost its steps to the others.

- **The database is away for longer than that:** nobody could say anything, so once it is back, each instance keeps its steps.
- **An instance stands still for longer than that,** or only it is cut off: its steps start elsewhere, and what it still writes for them is refused.
- **A step may take hours:** `lease` has nothing to do with how long it runs. `limit` stops one that takes too long.

### The database

| Database | For several machines |
|---|---|
| Dovy-DB | A [cluster](../../../db/docs/clusters.md) of three nodes |
| PostgreSQL, MySQL | A primary and a standby that takes over. A commit must wait for the standby (`synchronous_standby_names` in PostgreSQL), else the last ones are lost with the primary |
| SQLite | One machine only |

Name every server in the address, separated by commas: each connection goes to one that answers. For a primary with a standby, add `target_session_attrs=read-write`, which passes over the server that only reads.

The instances only follow such a switch. For PostgreSQL and MySQL, a tool of your own or your cloud provider decides it; a Dovy-DB cluster does it by itself.

[How this is tested](status.md): instances killed, databases losing a machine, networks cut.

### The pages

Put a load balancer before the instances. The example answers `/health` with 200 as long as it reaches the database.

`sessionsIn { database() }` keeps who is signed in with the flows, so people stay signed in whichever instance answers:

```dovy
let kept = sessionsIn { database() }
let sessions = Sessions(kept)
let door = PasswordSignIn(accountOf, kept)
```

## Move to another database

`copyFlows(from, to)` copies the flows made in the pages, every run with its history, and where each schedule stands. Stop the programs that serve the flows, copy, and start them with the new address. Runs that were under way go on.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../../LICENSE-DOCS), like Dovy's specification and documentation.
