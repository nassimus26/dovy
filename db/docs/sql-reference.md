# SQL reference

Dovy-DB speaks a subset of PostgreSQL's SQL, through `Session(db).execute(sql, params)` when embedded and through the PostgreSQL wire protocol when run as a server. Unquoted names are case-insensitive; `"Quoted"` names keep their case. Parameters are written `$1`, `$2`, ...

## Statements

```sql
create table t (c type, ...) [with (storage = rows | columns)]
alter table t set storage = rows | columns
create index i on t (c)
drop table t
drop index i

insert into t [(c, ...)] values (e, ...), ...
update t set c = e, ... [where e]
delete from t [where e]

select [distinct] items
  from t [a] [[left] join u [b] on e] ...
  [where e] [group by e, ...] [having e]
  [order by e [asc | desc], ...] [limit n] [offset n]
  [for update | for no key update | for share | for key share [nowait | skip locked]]

begin [isolation level serializable | repeatable read | read committed]
commit
rollback
savepoint s
rollback to [savepoint] s
release [savepoint] s
lock table t in <mode> mode [nowait]
```

`from` and `join` also take a table function: `from vector_search('v', '[1, 0]', 5) v`. The functions are listed in [Data models](data-models.md#mixing-models-in-sql).

Outside `begin ... commit`, each statement (over the wire, each `Sync`) runs in its own transaction.

## Types

| SQL | Dovy-DB |
|---|---|
| `int`, `integer`, `bigint` | 64-bit integer |
| `float`, `real`, `double precision` | 64-bit float |
| `text`, `varchar` | text (UTF-8) |
| `boolean` | boolean |

## Expressions

- Literals, parameters, columns (`c` or `t.c`).
- `+ - * / %`, `||` (concatenation).
- `= <> != < <= > >=`, `and`, `or`, `not`.
- `is [not] null`, `[not] in (...)`, `between`, `like`.
- Functions: `count`, `sum`, `avg`, `min`, `max`, `lower`, `upper`, `length`, `coalesce`, `abs`.
- On collections: `doc->'member'` (JSON), `doc->>'member'` (text), `->>n` (array element), and casts `::int`, `::float`, `::text`, `::boolean`.

## Collections

A document collection reads as a relation `(id text, doc text)`. `insert into people (doc) values ('{"_id": "ada", "name": "Ada"}')` adds a document; `where`, `order by`, joins and aggregates work on it like on a table.

## Errors

Errors carry PostgreSQL's SQLSTATE codes: `42601` syntax error, `42P01` undefined object, `42P07` duplicate object, `42703` undefined column, `42883` undefined function, `22023` invalid parameter value, `0A000` feature not supported, and the transaction codes listed in [Transactions](transactions.md#errors).

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
