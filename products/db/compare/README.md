# The same questions to PostgreSQL, PostGIS and Dovy-DB

The numbers of [Full-text search](../docs/full-text-search.md) and [Geospatial data](../docs/geospatial.md) that say how many answers agree with PostgreSQL's and PostGIS's come from here. Run it after a change to `products/db/search`, `products/db/geo` or how SQL calls them.

| File | What it is |
|---|---|
| `text_questions.py` | Prints 1,692 full-text queries: parsing, stemming, `tsquery` operators, matches, `ts_rank`, `ts_rank_cd` |
| `gis_questions.py` | Prints 5,910 geometry queries: relations and distances of 900 random pairs, formats, measures, transforms, the sphere |
| `src/main.dovy` | Answers a file of queries with Dovy-DB, as `psql -At` prints them |
| `compare.py` | Compares the two files of answers: text exactly, numbers within the tolerance written at its top |

The questions are random with a fixed seed: every run asks the same ones.

## Running it

It takes a minute, and needs Docker, Python 3 and `dovy`. In this directory:

```sh
dovy build --release .
docker run -d --rm --name compare-text -e POSTGRES_HOST_AUTH_METHOD=trust postgres:17
docker run -d --rm --name compare-gis --platform linux/amd64 -e POSTGRES_HOST_AUTH_METHOD=trust postgis/postgis:16-3.4
W=$(mktemp -d)
for k in text gis; do
  until docker exec compare-$k psql -h localhost -U postgres -Atc 'select 1' >/dev/null 2>&1; do sleep 1; done
  python3 ${k}_questions.py > $W/$k.sql
  sed 's/$/;/' $W/$k.sql | docker exec -i compare-$k psql -h localhost -U postgres -At 2>&1 |
    grep -Ev 'NOTICE|^(DETAIL|HINT):|^LINE [0-9]|^ *\^' > $W/$k.reference
  target/release/dovydb_compare $W/$k.sql $W/$k.db > $W/$k.dovy
  python3 compare.py $W/$k.sql $W/$k.reference $W/$k.dovy
done
docker stop compare-text compare-gis
```

The `grep` takes out what `psql` prints around an error, so that each query leaves one line.

## What to expect

On 2026-12-25, against PostgreSQL 17.11 and PostGIS 3.4.3:

- **Full text**: 1,686 of 1,692 the same. The six others are characters PostgreSQL's parser drops and Dovy-DB keeps (`x²`, `½`) and leading `./`, `../` and `~/` of file paths.
- **Geometry**: 5,850 of 5,910 the same. The 60 others are areas of triangles on the sphere, where PostGIS is up to 0.7% from Girard's theorem and Dovy-DB 4 in a billion.

`compare.py` exits with 1 as long as anything differs, these included: read what it prints. A difference that is not one of these is a regression, or a bug found.
