# Reactive API

Dovy-DB pushes what changes to the programs that read it. A program does not poll a table to find new rows: it asks for the changes, or for a query to be kept up to date, and gets each commit's effect as it commits. Caches, user interfaces, search indexes, notifications and event pipelines are built on this.

Everything here is read by pulling. Each kind of watch has a `next()` that waits for the next event, and an `events()` that gives the same events as a `Seq` (chapter 28 of the specification), so they combine with `map`, `filter`, `batch`, `debounce`, `throttle` and the other stages of a sequence. A reader that does not ask is not sent anything, so a slow reader never slows the database's commits. One that falls behind is caught up from the log, so it never misses or repeats a commit.

## Levels

| Level | Call | Gives |
|---|---|---|
| Commits | `db.changes(since)` | every commit: its token, wall time and writes ([replication](replication.md)) |
| Keys | `db.watchKeys(low, high, since)` | the commits that write keys in `[low, high)`, with only those writes |
| Rows | `table.watch(db, since)` | `RowChange(commit, id, row)` for each row a commit inserts, updates or deletes (`row` is null for a delete), with sealed columns opened |
| Live query | `table.live(db, select, ranges)` | the query's result now, then each change of it |
| Live SQL | `session.live("select ... where ...")` | a live query from SQL, with its column names |
| Live aggregate | `table.liveAggregate(db, query, ranges)` | the groups of `count`, `sum`, `min` and `max` over a live query's rows, again at each change, with the commit token |
| Live SQL aggregate | `session.liveAggregate("select state, count(*), sum(n) from t where ... group by state")` | the result's rows again at each change of the rows it folds, with the commit token: group columns and `count`, `sum`, `avg`, `min` and `max` of columns |
| Live documents | `collection.live(db, filter)` | `DocEvent.Snapshot`, then `Added`, `Changed` and `Removed` documents matching a document filter, sealed fields opened |
| Live places | `index.live(db, region)` | `GeoEvent.Snapshot` of the places in a `GeoRegion` (a circle, a box or a polygon), then each place that `Entered` it, `Moved` inside it or `Left` it, in plain and encrypted geo indexes |
| Live window | `store.live(db, series, from, to)` | `SeriesEvent.Snapshot` of a series' points in `from..<to`, then each point `Added`, `Changed` (a late point replacing one) or `Removed` (retention); sealing the head into chunks gives nothing |
| Graph watch | `graph.watch(db, since)` | `GraphChange`: each node and edge a commit sets or removes, a removed edge with its ends and type |
| Vector watch | `index.watch(db, since)` | `VectorChange`: each vector a commit adds, replaces (`Set`, with its values and payload) or removes |

A watch starts now unless it is given a commit token (`since`). It gives the commits after that token, starting with those the log still holds, so a reader that stops can go on later from the last token it handled (`watch.token`). A token older than the log fails with SQLSTATE 55000, as for the change feed.

## LISTEN and NOTIFY

Over the PostgreSQL wire protocol, `LISTEN channel`, `UNLISTEN channel` (or `*`) and `NOTIFY channel, 'payload'` work as in PostgreSQL in the simple query protocol: a notification sent inside a transaction block is sent when it commits and dropped when it rolls back, and a listening connection receives it (a `NotificationResponse`) between transactions, before its next ready message. Channel names are lowercased unless quoted.

## SUBSCRIBE over the wire

A client of the PostgreSQL wire protocol follows a live query with `SUBSCRIBE`, in the simple query protocol and outside a transaction block:

```sql
SUBSCRIBE (select id, state from jobs where state = 'ready');
SUBSCRIBE TO jobs UP TO 120;
COPY (SUBSCRIBE (select id, state from jobs where state = 'ready')) TO STDOUT;
```

The answer is a `COPY` out in the text format, one line per row: the commit token, `1` for a row that comes in or `-1` for one that goes, then the row's columns. The snapshot's rows come first at its token; then each commit's changes, a changed row as its old values out and its new values in, so summing the lines up to a token gives the result at that token. It takes the queries `session.live` takes (one table, a filter the scan decides exactly) and runs until the client goes away, an error, or with `UP TO n` the first change at token `n` or later; the snapshot is always sent. `psql` shows it with `COPY (SUBSCRIBE ...) TO STDOUT`. A subscriber that leaves is noticed at the next line the server writes to it.

## Live queries

A live query's first event is `LiveEvent.Snapshot(rows, token)`: the rows that match at one snapshot, and that snapshot's commit token. After it, each commit that touches the table gives, for each row it touches:

- `Added(row, token)`: the row now matches and did not before.
- `Changed(row, token)`: the row matched and still does, with new values.
- `Removed(id, token)`: the row matched and is deleted or no longer matches.

A commit that touches rows outside the result gives nothing. Applying the events in order to the snapshot gives exactly the result the query gives at each commit token. A commit's events come together, in key order, so a reader that wants whole commits groups them by token.

```dovy
let jobs = session.live("select id, state from jobs where state = 'ready' and prio >= 5")?
for e in jobs.events() {
    match e {
        LiveEvent.Snapshot(rows, _) -> show(rows)
        LiveEvent.Added(row, _) -> add(row)
        LiveEvent.Changed(row, _) -> replace(row)
        LiveEvent.Removed(id, _) -> remove(id)
    }
}
```

A live SQL query reads one table and filters by a conjunction of `column = value`, `<=`, `>=`, `between` and `in`, the filters the engine decides exactly while it scans. It has no joins, grouping, ordering, limits or locking clauses. Others are refused with SQLSTATE 0A000.

## The other models

Places, time series, graphs and vectors are followed the same way, through the change feed, read by pulling and resumed from a token. A live region is a geofence: its snapshot is the places inside, then each place that comes in, moves inside or leaves, whether it was put, moved or removed.

```dovy
let near = places.live(db, GeoRegion.Circle(GeoPoint(48.8566, 2.3522), 2000.0))?
for e in near.events() {
    match e {
        GeoEvent.Snapshot(hits, _) -> show(hits)
        GeoEvent.Entered(h, _) -> alert("${h.id} is ${h.distance} m away")
        GeoEvent.Moved(h, _) -> update(h)
        GeoEvent.Left(id, _) -> remove(id)
    }
}
```

A live window of a time series keeps the points of `from..<to` as the series stores them, head and chunks, so a commit that seals the head gives no event, a late point that replaces a sealed one gives `Changed`, and retention gives `Removed`. Graph and vector watches give each node, edge or vector a commit writes, decoded; they are the input of indexes and caches kept outside the database.

## How it works

Every watch reads the change feed. A row watch keeps the writes under the table's prefix and decodes them: a row table's key is its row id and its value the row, and a column table's rows are inserted into its delta, deleted there or marked deleted in a sealed chunk (the mark names the chunk and the row's place, and the chunk's id column gives the row id). A commit that moves delta rows into chunks also writes chunk metadata, so its delta deletions are not reported as deletions. A live query scans at one snapshot and then reads the row watch from that snapshot's token, so no commit is seen twice or missed between the two. It keeps the ids of the rows in its result, which is how it tells `Added` from `Changed` and knows when an update takes a row out of it.

## Not yet

- Live queries over a cluster: each range has its own feed, and one token for the whole cluster comes with cluster-wide change feeds.
- Live queries with joins and `order by ... limit` (a live top-n); live aggregates folded by change rather than again over the result, and with `having` and `order by`.
- Live nearest-neighbour queries of vectors, and live graph patterns (`follow` kept up to date).
- `SUBSCRIBE` in the extended query protocol and over a cluster, and notifications pushed to a connection while it is idle (they are delivered before its next ready message, between transactions).
