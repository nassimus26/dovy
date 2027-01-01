# Security: encryption at rest

This page is about data on the disk. For who may connect, and what each user may read or change, see [Users and their rights](user-rights.md).

> Status: all three levels work (2026-12-10), tested in `products/db/core/src/crypt_test.dovy`, `products/db/documents` and `products/db/sql`. Indexes on encrypted data are blind (below). An encrypted geo index (`createGeoIndex(encrypted = true, precision = 10)`) seals each place's point and payload, keeps its id in keys only as a token, and names in keys only a coarse cell of `precision` bits per axis (10 bits is about 20 km of latitude): that cell is what the index tells of where a place is, and queries read every place of the coarse cells they touch before keeping the exact matches.

**Blind indexes.** An index on an encrypted table or collection, or on a column or field sealed `deterministic`, keeps in its keys a token of each value, 16 bytes of HMAC-SHA-256 under a key of the index's own (`FieldKey.token`), never the value. It finds rows by equality (`=`, `in`, a plain value, `$eq`, `$in`) and keeps unique constraints; ranges and ordering run as filters after the read. It reveals which rows share a value, as deterministic sealing does. A column or field sealed `randomized` refuses an index (`0A000`), since it promises that equal values look different. Dropping the index erases its key.

Dovy-DB encrypts data at rest at three levels, which can be combined:

| Level | What is sealed | Who can read it |
|---|---|---|
| **Database** | Every file: log records, table blocks (row tables, column chunks, every model's keys and values), archived log segments, backups | A process that opens the database with its master key |
| **Table or collection** | The values of that table's rows or that collection's documents, before they reach the engine | The same, through that object's own data key; dropping the object destroys its key |
| **Column or field** | The values of one column, or one document field | The same, through the column's or field's own data key |

The levels are independent: a table can be encrypted inside a plain database (only its values are sealed), and a column can be encrypted inside an encrypted table, to keep its key apart or erase it alone.

All sealing is AES-256-GCM through the standard library's `crypto` (AWS-LC), which authenticates as well as encrypts: changed bytes are detected, never read as data.

## Keys

Keys are in two layers (envelope encryption):

- A **master key** is supplied by the program each time it opens the database, from `crypto.keystore`, a cloud KMS or any store it trusts. It never reaches the database's files.
- **Data keys** are random keys the database makes: one current key for its files, and one per encrypted table, collection, column or field. Each is stored only wrapped (sealed) by a master key, with the master key's id.

```kotlin dovy
let master = MasterKey("2026-12", AeadKey.from(Aead.Aes256Gcm, secretBytes)?)
let db = Database.open("/data/shop", Options(encryption = Encryption([master])))?
```

`Encryption(masterKeys, files = true)`: the first master key wraps new data keys; the others are kept to unwrap keys wrapped before a rotation. With `files = false` the files stay plain and only objects declared encrypted are sealed.

**Rotation.**

- `db.rotateDataKey()` makes a new data key for the files; new log segments and tables use it, older files keep naming the key they were sealed with, and compaction rewrites them under the new one. A data key no file names any more is removed.
- `db.rewrapKeys(newMaster)` seals every data key again under a new master key, without rewriting any data; afterwards the old master key is no longer needed.

**Crypto-erase.** Dropping an encrypted table, collection, column or field deletes its data key, so its values cannot be read again from the database's files, even before compaction removes them. Backups taken before the drop still hold the wrapped key, and are readable with the master key until they expire.

## Tables, collections, columns and fields

```kotlin dovy
let cards = catalog.createTable(t, "cards",
    [Column("id", ColumnType.Integer), Column("owner", ColumnType.Text, encrypted = Sealing.Deterministic), Column("pan", ColumnType.Text, encrypted = Sealing.Randomized)],
    encrypted = true)?
let people = createCollection(catalog, t, "people", fields = [EncryptedField("ssn"), EncryptedField("contact.email", Sealing.Deterministic)])?
```

```sql
create table cards (id int, owner text encrypted deterministic, pan text encrypted) with (encrypted = true)
```

- **Randomized** sealing (the default) uses a fresh random nonce per value: equal values look different.
- **Deterministic** sealing derives the nonce from the value with HMAC-SHA-256 under the field's key, so equal values seal identically and equality lookups, `in`, joins and unique indexes work, at the cost of revealing which values are equal. Ranges, ordering and `like` on such a column need the values decrypted, so they run as filters after the read.
- Row ids, document ids, keys of the key-value model and object names stay plain, so lookups and ordering work; values that must stay secret do not belong in them.
- Encrypted columns of column tables keep no chunk statistics (minimum and maximum would reveal values), so scans cannot skip chunks by those columns; their ranges are checked after the values are opened.
- An encrypted object's values are sealed by the engine when its transaction commits, with the value's own key as additional data, so a value moved under another key does not authenticate. Columns and document fields are sealed by their model with a key of their own (`E/col:<object>/<field>`), and a sealed document field is stored as `{"$sealed": "<hex>"}`.
- Without the master key, plain objects of the database still read; an encrypted one fails with `28000`.
- Converting an encrypted table between row and column storage keeps it sealed under new keys and erases the old ones.

## Errors

| SQLSTATE | When |
|---|---|
| `28000` | The database or an object is encrypted and no master key was given, or none of the given keys unwraps its data key |
| `XX001` | A sealed log record, block or value does not authenticate: the bytes were changed or damaged |

## What it does not protect

Encryption at rest protects files, disks, snapshots and backups that leave the process. It does not protect against a process that holds the master key (it reads everything), against what an operating system swaps or dumps from memory, or against traffic analysis of sizes and access patterns. Connections are protected separately, by TLS in the server.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
