# Data models

Every model keeps its data in the same transactional key-value store, so one transaction can change a table, a collection, a vector index and a graph together, and a backup holds them all. A model is a package: a program links only the models it imports, and the catalog (`Catalog([...])`) names the ones it uses. Asking for an object whose model is not linked fails with SQLSTATE `42704`.

Each model's calls take the transaction as their first argument (`any Kv`: a `Transaction`, or the engine's own `Txn` when embedded without the actor).

| Model | Package | Catalog model | Create, then open |
|---|---|---|---|
| Tables, row or column storage | `dovydb` (products/db/core) | `Tables()` | `catalog.createTable`, `catalog.table` |
| Buckets (plain key-value) | `dovydb` | `Buckets()` | `createBucket`, `bucket` |
| Key spaces (JSON values, indexes, time to live) | `dovydb_keyspaces` | `KeySpaces()` | `createKeySpace`, `keySpace` |
| Documents | `dovydb_documents` | `Documents()` | `createCollection`, `collection` |
| Vectors | `dovydb_vectors` | `Vectors()` | `createVectorIndex`, `vectorIndex` |
| Places (points) | `dovydb_geo` | `Places()` | `createGeoIndex`, `geoIndex` |
| Shapes (R-tree) | `dovydb_geo` | `Shapes()` | `createShapeIndex`, `shapeIndex` |
| Full text | `dovydb_search` | `SearchIndexes()` | `createSearchIndex`, `searchIndex` |
| Graphs | `dovydb_graph` | `Graphs()` | `createGraph`, `graph` |
| Time series | `dovydb_timeseries` | `TimeSeriesModel()` | `createTimeSeries`, `timeSeries` |

## Tables: rows or columns

A table has typed columns (`Integer`, `Float`, `Text`, `Boolean`) and a storage:

- `Storage.Rows` keeps each row under its own key. It suits short transactions that read and write a few rows.
- `Storage.Columns` keeps each column in compressed chunks of 65,536 rows, with each chunk's minimum and maximum, so a scan reads only the columns it selects and skips the chunks a range rules out. New rows land in a row-shaped delta first; `moveRows` folds them into chunks.

```kotlin dovy
let t = db.begin()
let sales = catalog.createTable(t, "sales", [Column("day", ColumnType.Integer), Column("amount", ColumnType.Float)], Storage.Columns)?
sales.insert(t, [Datum.I(20261210), Datum.F(12.5)])?
let (rows, stats) = sales.scan(t, select = [1], ranges = [Range(0, low = Datum.I(20261201))])?
t.commit()?
```

`catalog.setStorage(t, "sales", Storage.Rows)` converts a table in one transaction. In SQL: `create table ... with (storage = columns)` and `alter table ... set storage = rows`.

## Documents

A collection holds JSON documents keyed by `_id` (one is made up when a document has none). Filters and updates follow the familiar document-database shape:

- Filters: equality on a path (`"address.city"`), `$eq $ne $gt $gte $lt $lte $in $nin $exists`, `$and`, `$or`.
- Updates: `$set`, `$unset`, `$inc`, `$push`.
- `find(t, filter, sort, skip, limit)`, `count`, `update`, `deleteWhere`, `replace`, `delete`, and `explain`, which says which index a filter would use.
- `createIndex(t, "path", unique = true)`: path indexes keep values in an order-preserving encoding; a unique index is checked before anything is written.

In SQL a collection is a relation with two columns, `id` and `doc`. `doc->'a'` reads a member as JSON, `doc->>'a'` as text, `->>1` reads an array element, and `::int`, `::float`, `::text`, `::boolean` cast:

```sql
select id, doc->>'name' from people where (doc->>'age')::int > 40 order by id
```

## Key spaces

A key space holds JSON values under string keys. `createKeySpace(catalog, t, "sessions", ttl = 30min)` gives its values a time to live; without one they stay.

- `get`, `put(t, key, value, ttl)`, `putIfAbsent`, `compareAndSet(t, key, expected, value)`, `expire(t, key, ttl)`, `delete`, `scan(t, prefix, limit)`, `count`.
- `createIndex(t, "user", unique = true)` keeps a secondary index on a path, and `find(t, "user", value)` reads through it. `find` on a path without an index fails with `42704`, so a slow scan is never a surprise.
- Index entries expire with their value.

A bucket (`Bucket`) is the plainer form: bytes under keys, without indexes. A key space cannot be encrypted by itself yet; encrypt the database's files.

## Vectors

`createVectorIndex(catalog, t, "products_v", VectorConfig(dims = 3, metric = Metric.Cosine))` makes an HNSW index (`m`, `efConstruction` tunable). `add(t, id, vector, payload)`, `search(t, query, k, ef, filter)` for approximate nearest neighbours, `exact(...)` for a full scan. Metrics: `L2` (squared Euclidean), `Cosine`, `Dot`.

`rebuildVectors(catalog, t, name, config)` makes the graph again with other settings, and `reembedVectors(catalog, t, name, config) { id, payload, old -> ... }` with other vectors, for another dimension or model. A cosine index keeps its vectors normalized, so it can only go to another metric by `reembedVectors`.

## Full text

`createSearchIndex(catalog, t, "posts", SearchConfig([SearchField("title", "english", boost = 2.0), ...]))` keeps an inverted index of documents, searched by words, phrases, prefixes and misspelt words, and ranked by BM25. In SQL it is PostgreSQL's `tsvector` and `tsquery` with a `gin` index, or an index of the method `search`; `hybrid_search` joins it with vectors in one ranking. See [Full-text search](full-text-search.md).

## Places and shapes

A place index keeps points (`GeoPoint(lat, lng)`) under Z-order cell ids: `within(t, center, meters)`, `inBox`, `inPolygon`, `nearest(t, center, k)`. Distances are in metres on a sphere.

`rebuildGeoIndex(catalog, t, name, encrypted = true, precision = 10)` seals an index that was plain, or opens one that was sealed.

A shape index is an R-tree of points, lines, polygons and boxes: `intersecting(t, shape)`, `within(t, area)`, `containing(t, point)`, and `stats` for the tree's height and size.

Geometries of every kind, PostGIS's column types and `ST_` functions in SQL, reference systems and a `gist` index are in [Geospatial data](geospatial.md).

## Graphs

Nodes have labels and JSON properties; edges have a type, a direction and properties. `neighbours`, `edges`, `withLabel`, `reachable(t, start, depth)`, `shortestPath(t, from, to)`, and `follow(t, start, steps)` for patterns of typed steps (each `Step` names a type, a direction, labels and an optional test).

A graph can declare types, which are checked against what it holds and then on every write:

```kotlin dovy
var g = createGraph(catalog, t, "social")?
g = g.declareNode(catalog, t, NodeType("Person", required = ["name"]))?
g = g.declareEdge(catalog, t, EdgeType("KNOWS", from = "Person", to = "Person", unique = true))?
```

A missing property fails with `23502`, a node of the wrong label at an edge's end with `23514`, and a second edge of a unique type between two nodes with `23505`. Labels and edge types that are not declared stay free. A `Graph` checks the types it knew when it was opened: open it again after they change.

## Time series

`append` or `appendAll` points `(ts, value)` to a named series. Points are kept in a head, then sealed into compressed chunks of 1,024 points. `range(t, series, from, to)` returns `[from, to)`. `aggregate(..., bucket, Aggregate.Avg)` (also `Min Max Sum Count First Last`), `downsample` into another series, and `dropBefore(t, ts)` for retention.

A store can keep this policy itself: `createTimeSeries(catalog, t, "metrics", retention = 90d, rollups = [Rollup(1h, Aggregate.Avg, keep = 365d)])`. `maintain(t, now)` then makes each rollup, a series of its own such as `cpu@1h.avg`, from the buckets that are over, and drops the points past their time. Nothing calls it for you: run it from a [scheduled job](../../flow/flow/docs/jobs.md). A point that comes late is counted while its whole bucket is still kept.

## Changing a schema

The `dovydb_migrate` package versions every model with the SQL tables, in one history: step files, rollback, checks at startup, and migrations written from your annotated types. See [Dovy-DB's documents and other models](../../../docs/12-data-and-repositories.md#dovy-dbs-documents-and-other-models).

## Mixing models in SQL

A program hands the SQL session the table functions it wants, and a query joins them with tables and collections:

```kotlin dovy
let s = Session(db, functions = [VectorSearch(), GeoWithin(), GraphMatch(), SeriesRange()])
```

| Function | Columns | Arguments |
|---|---|---|
| `vector_search(index, '[x, y, ...]', k [, exact])` | `id`, `distance` | `exact = true` scans every vector |
| `geo_within(index, lat, lng, meters)` | `id`, `lat`, `lng`, `distance` | |
| `geo_nearest(index, lat, lng, k)` | `id`, `lat`, `lng`, `distance` | |
| `shapes_containing(index, lat, lng)` | `id` | |
| `shapes_in_box(index, minLat, minLng, maxLat, maxLng)` | `id` | |
| `search(index, query [, k])` | `id`, `score` | the [query language](full-text-search.md#queries); 10 without `k` |
| `search_facets(index, query, field [, k])` | `value`, `count` | |
| `hybrid_search(text index, query, vector index, '[x, ...]', k [, text weight, vector weight])` | `id`, `score`, `text_rank`, `vector_rank` | |
| `graph_neighbours(graph, node [, type [, out \| in \| both]])` | `id` | |
| `graph_match(graph, start, 'knows>, works_at>:Company')` | `start`, `end`, `path`, `length` | `>` follows an edge out, `<` in; `:Label` tests the node reached |
| `series_range(store, series, from, to)` | `ts`, `value` | `to` is excluded |
| `series_buckets(store, series, from, to, bucket, 'avg')` | `ts`, `value` | `avg min max sum count first last` |

```sql
select p.name, g.id
from vector_search('products_v', '[1, 0, 0]', 3) v
join products p on p.id = v.id
join geo_within('stores', 48.8606, 2.3376, 5000) g on g.id = p.store
order by v.distance
```

An unknown function or a wrong number of arguments fails with `42883`, a bad argument with `22023`, and `for update` on a function with `0A000`. A program can add its own function by implementing the `TableFunction` trait (`functionName`, `functionColumns`, `functionRows`), or a whole module's types, functions, operators and index methods by implementing `SqlExtension`: `Session(db, extensions = [TextSearch(), Gis(), Hybrid()])`.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
