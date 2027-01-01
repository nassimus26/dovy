# Status

Everything the guide describes works. This page says where it is tested.

| Feature | Tested by |
|---|---|
| Jobs added in a transaction, retried, ended with their handler's writes, never held twice | `products/db/flow/src/jobs_test.dovy` |
| A cluster that loses a node while its jobs run | `products/db/flow/src/cluster_test.dovy` |
| Jobs in Dovy-Cache, on one node, on Redis and on a cluster | `products/cache/flow/src/jobs_test.dovy`, `cluster_test.dovy` |
| Flows: results, failures, branches, items, limits, late runs, past dates, restart, cancel, history, events, approvals, programs | `products/flow/flow/src/flows_test.dovy` |
| Flows on Dovy-DB and SQLite with several workers | `products/db/flow-check/src/databases_test.dovy` |
| Flows on PostgreSQL, MySQL, SQLite and Dovy-DB while workers and the database are killed at random | `products/db/flow-check/flow_kill.py` |
| The same with the workers on machines of their own, cut off from the network at random, with clocks that differ | `products/db/flow-check/flow_cut.py` |
| A limit shared by programs on MySQL, when others take the last places | `products/db/flow-check/flow_limits.py` |
| How soon a killed program's steps go on elsewhere, and that a busy processor or a database that stands still moves none | `products/db/flow-check/flow_takeover.py` |
| The database loses machines: each node of a Dovy-DB cluster in turn, and a PostgreSQL primary whose standby takes over | `products/db/flow-check/flow_failover.py` |
| One program killed and away for a while; two asked to stop in turn while they work | `products/db/flow-check/flow_stop.py` |
| The script of a drawing: random drawings and their scripts give the same steps and results, and back | `products/flow/flow-studio/src/code_test.dovy` |
| The pages and the editor through three instances, one killed before each request | `products/db/flow-check/flow_pages.py` |
| Web pages, and who may use them | `products/flow/flow-web/src/pages_test.dovy` |
| The editor: each kind of step, mistakes, rights, what a script can't reach | `products/flow/flow-studio/src/studio_test.dovy`, `pages_test.dovy` |
| Versions of a flow made in the browser, published while others run | `products/flow/flow/src/made_test.dovy`, `products/db/flow-check/flow_kill.py` |
| Schedules and delays | `products/flow/flow/src/jobs_test.dovy` |
| Queues from SQL | `products/db/sql/src/queues_test.dovy` |
| The former names beside the new ones | `products/db/flow/src/names_test.dovy` |

Not built yet: ready-made connections to other services.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../../LICENSE-DOCS), like Dovy's specification and documentation.
