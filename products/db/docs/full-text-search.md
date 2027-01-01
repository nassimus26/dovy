# Full-text search

`dovydb_search` (`products/db/search`) finds documents by their words. Its inverted index is made of keys of the database's own key space, written in the transaction that writes the rows: a rolled-back transaction leaves nothing in the index, a snapshot searches the index as it was, and a backup holds both.

It is used three ways, over the same indexes: from Dovy, from SQL with PostgreSQL's own text-search types and functions, and from SQL with a BM25 index.

## In Dovy

```kotlin dovy
let catalog = Catalog([Tables(), SearchIndexes()])
let t = db.begin()
let posts = createSearchIndex(catalog, t, "posts", SearchConfig([
    SearchField("title", "english", boost = 2.0),
    SearchField("body", "english"),
    SearchField("lang", "keyword"),
]))?
posts.put(t, "p1", ["title": "Hot backups", "body": "A backup taken while transactions run.", "lang": "en"])?
t.commit()?

let r = db.begin()
let found = posts.search(r, matchAll("backup").both(prefix("trans")).boost(1.5), limit = 10)?
let typed = posts.searchText(r, "title:backup^3 \"while transactions\"~2 -cache")?
let marked = posts.highlight(r, "p1", matchAny("backup"))?
let byLang = posts.facets(r, matchAny("backup"), "lang")?
```

`put` replaces the document of an id, `putAll` puts many as one segment, `remove` takes one out, `get` gives the fields back, `count` counts what a query matches, `stats` says how many documents, segments and dead documents there are, and `fold` merges segments. Two transactions that put the same id at once without locking it can both be kept under read committed; use a table and its index in SQL, or a serializable transaction, when writers race for one id.

### Queries

| Built in Dovy | Typed (`parseQuery`, `searchText`, SQL's `search`) | Matches |
|---|---|---|
| `matchAll("dovy database")` | `dovy database` | both words, each in any field |
| `matchAny("dovy database")` | `dovy or database` | either word |
| `phrase("hot backup", slop = 2)` | `"hot backup"~2` | the words in order, up to 2 places from where the phrase puts them |
| `prefix("data")` | `data*` | words that start so |
| `fuzzy("databse")` | `databse~`, `databse~1` | words within 1 or 2 edits, by the word's length unless given |
| `q.both(r)`, `q.either(r)`, `q.without(r)` | `a and b`, `a or b`, `a not b`, `-b`, parentheses | |
| `matchAll("dovy", field = "title").boost(3.0)` | `title:dovy^3` | one field, and what it is worth |

A boost of 0 makes a part a filter: it chooses documents and adds nothing to their score. Text that is not a query fails with `42601` and the place of the mistake.

### Analyzers

| Name | What it makes of a text |
|---|---|
| `standard` | Unicode words, in lower case, accents folded |
| `simple` | the same, accents kept |
| `english`, `french` | `standard`, without the language's stop words, each word cut to its stem (Porter 2 for English, Snowball's for French, which also drops elisions: `l'arbre` is `arbre`) |
| `english_plain`, `french_plain` | the language's stems and stop words, accents kept |
| `trigram` | every three characters, for parts of words and misspelt ones |
| `keyword` | the whole value as one term, for filters and facets |

`addLanguage(Language("german", stops, stem))` adds a language, and with it the analyzers `german` and `german_plain`. Only English and French come with the package.

### Scores

Documents are ranked by BM25 (`k1` = 1.2, `b` = 0.75), a document's fields added up after their boosts. The counts a score needs are taken when the query runs, from every shard, so the score is exact: a document deleted or replaced counts no more at once, and a cluster gives the scores one node would.

### Live queries

`posts.live(db, query)` gives the ids that match now, then each document that `Entered`, `Changed` or `Left` with each commit. Every changed document is run through the query in memory, so following a query costs what is written, not what the index holds. It tells which documents match, not their scores, which move with every document written. See the [Reactive API](reactive.md).

## In SQL, as in PostgreSQL

A session or server given the extension `TextSearch()` has PostgreSQL's types and functions; the `dovy-db` server has it already.

```sql
create table docs (
  id int primary key, title text, body text,
  tsv tsvector generated always as (to_tsvector('english', title || ' ' || body)) stored);
create index docs_tsv on docs using gin (tsv);

select id, title, ts_rank(tsv, q) as rank, ts_headline('english', body, q)
from docs cross join websearch_to_tsquery('english', '"hot backup" -cache') q
where tsv @@ q
order by rank desc limit 10;
```

An index on an expression, `using gin (to_tsvector('english', body))`, works too.

| Group | What there is |
|---|---|
| Types | `tsvector` (positions, weights `A` to `D`), `tsquery` |
| Making them | `to_tsvector`, `to_tsquery`, `plainto_tsquery`, `phraseto_tsquery`, `websearch_to_tsquery`, with or without a configuration; `default_text_search_config` |
| Operators | `@@`, `\|\|`, `&&`, `<->` (`!!` is written `not` in a query's text) |
| Ranking and showing | `ts_rank`, `ts_rank_cd` (weights and normalization), `ts_headline` with its options |
| Others | `setweight`, `strip`, `length`, `numnode`, `ts_delete`, `tsquery_phrase`, `get_current_ts_config`, `unaccent` |
| Configurations | `english`, `french`, `simple` (also as `pg_catalog.english`) |

PostgreSQL 17.11 was asked the same 1,692 questions (parsing, stemming, operators, matching, ranks): 1,686 answers are the same, ranks to six decimals. The six others are characters its parser drops and this one keeps (`x²`, `½`) and leading `./`, `../` and `~/` of file paths. The questions and how to ask them again are in [products/db/compare](../compare/README.md).

What differs from PostgreSQL:

- `ts_headline` chooses its fragment by rules of its own, so the piece of text shown may differ; the words marked do not.
- Other languages, `create text search configuration`, dictionaries, thesauri, `gist` indexes on a `tsvector`, the operator `!!`, `ts_stat`, `ts_rewrite`, `querytree` and the functions that turn a `tsvector` into an array are not there.
- A selected `tsvector` or `tsquery` is described to the client as `text`, in PostgreSQL's written form.
- `create extension` accepts the extensions the server was built with and does nothing more; `pg_trgm` is not one of them: the `trigram` analyzer below does its work.

## In SQL, ranked by BM25

PostgreSQL's `ts_rank` does not know how rare a word is. An index of the method `search` ranks by BM25, over any number of columns:

```sql
create index posts_search on posts using search (title, body, lang)
  with (analyzer = english, title_boost = 2, lang_analyzer = keyword);

-- a condition among others, with its score
select p.id, p.title, _score, search_snippet('english', body, 'hot backup')
from posts p
where search_match('posts_search', 'title:backup or "hot backup"~2') and p.author = 7
order by _score desc limit 10;

-- the best as a relation, and counts by a field
select p.title, s.score from search('posts_search', 'hot backup', 10) s join posts p on p.id = s.id::int;
select value, count from search_facets('posts_search', 'backup', 'lang', 5);
```

| Option of `with` | Means |
|---|---|
| `analyzer`, `<column>_analyzer` | the analyzer of every column, or of one (`standard`) |
| `<column>_boost` | what a match in that column is worth (1) |
| `key` | the column whose text is the `id` of `search` (the primary key) |
| `shards` | 1 to 64 (1 on one node, 8 on a cluster) |

Other conditions of the `where` are applied to the rows the index finds. `search_match` is answered only by its index: once for a table in a query, and not under `or`; elsewhere it fails with `0A000`. `search` also reads the indexes made in Dovy with `createSearchIndex`.

## With vectors

`dovydb_hybrid` (`products/db/hybrid`) makes one ranking of a text query and a vector by reciprocal rank fusion: a document at place `r` of a list gets `weight / (60 + r)`, so scores of different kinds are never compared.

```sql
select p.title, h.score, h.text_rank, h.vector_rank
from hybrid_search('posts_search', 'hot backup', 'posts_vectors', '[0.1, 0.7, 0.2]', 10) h
join posts p on p.id = h.id::int
order by h.score desc;
```

Both lists are read in one transaction. Two more arguments weigh the text and the vector; in Dovy it is `hybridSearch`, and `fused` for two lists of ids of your own.

## How the index is kept

A write adds one small immutable segment (its dictionary, postings with positions, and lengths) and marks what it replaces as dead. Two transactions that index different documents write no key in common, so they neither wait for each other nor conflict. Segments are merged as they gather, by the writer that finds too many of one size, and by `vacuum`. `Session.checkIntegrity` compares every search index with its table.

**On a cluster** an index is cut into shards by document, and shards move and are replicated like any other keys. A query first counts its terms in every shard, then each shard scores its own documents on the node that leads its range, and the coordinator merges the best. A shard whose keys span several ranges, or that this transaction wrote to, is read by the coordinator instead: the answer is the same, with more network. The tests lose a node, remove and add replicas while rows are written, split a range inside a shard, and compare every score with one node's.

**A `tsvector` column** is stored packed: its lexemes in order behind a table of offsets, each with its positions and weights, so a match or a rank finds a word by halving and reads nothing else of the vector. Clients see PostgreSQL's written form, as before. Values written as text by an earlier version are read as they are, and packed when their row is next written.

**A `gin` index** keeps each lexeme's positions and weights. `where tsv @@ q order by ts_rank(tsv, q) desc limit 10` is ranked from the index, and only the rows that can be among the first ten are read. This holds for `ts_rank` and `ts_rank_cd`, with weights and with the normalizations 0, 1, 2, 4 and 32, over one table, when the match is the only condition. In the other cases every matching row is read and ranked.

Two things to know when a database made by an earlier version is upgraded: a `gin` index made before keeps answering but has no weights, so it ranks from the rows until it is dropped and created again; and an earlier version cannot read what this one writes, so upgrade every node of a cluster before writing a `tsvector`.

## Measured

On 57,638 posts, with every engine in a container of two processors on a machine that was not idle, `order by ts_rank(...) desc limit 10` takes 6.4 ms for a whole question that matches most of the posts, against PostgreSQL's 22 ms, with the same ten posts for 35 of 36 questions. The `search` index takes 3.4 ms (Elasticsearch 2.2 ms) and finds better answers than `ts_rank`. Loading took 26 s for the `search` index and 31 s for `gin`, where Elasticsearch took 5 s and PostgreSQL 6 s. Since 0.5.7 it is [as fast as PostgreSQL's](../../../bench/results/2026-12-30-dovy-db-0.5.7-vs-postgres-linux-x64.md): 7.6 s for `gin` against 8.6 s, on another machine. The conditions, and the rest of what Dovy-DB loses, are in [bench/search](../../../bench/search/README.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
