# Status

Everything the guide describes works. This page says where it is tested.

| Feature | Tested by |
|---|---|
| Jobs added in a transaction, retried, ended with their handler's writes, never held twice | `db/flow/src/jobs_test.dovy` |
| A cluster that loses a node while its jobs run | `db/flow/src/cluster_test.dovy` |
| Jobs in Dovy-Cache, on one node, on Redis and on a cluster | `cache/flow/src/jobs_test.dovy`, `cluster_test.dovy` |
| Schedules and delays | `packages/flow/src/jobs_test.dovy` |
| Queues from SQL | `db/sql/src/queues_test.dovy` |
| The names of 0.5 beside those of 0.6 | `db/flow/src/names_test.dovy` |

Not built yet: tasks that depend on each other, running a schedule again for past dates, a history of finished runs, and a web page.

## Licence

This documentation is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like Dovy's specification and documentation.
