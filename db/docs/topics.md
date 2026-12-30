# Topics: messages in your transactions

A topic is a list of messages that programs send and read in order. In Dovy-DB it is one more kind of data, beside tables and documents, so **one transaction can change a row and send a message**: both happen, or neither does.

```sql
create topic order_events with (partitions = 4, retention = '7 days');

begin;
update orders set state = 'paid' where id = 42;
insert into order_events (key, value) values ('42', '{"state": "paid"}');
commit;
```

## Read the messages

A consumer reads with a name of its own. It gets the messages it has not read yet, and its place moves when the transaction commits: work and place are kept together.

```sql
begin;
select key, value from topic_poll('order_events', 'billing', 100);
insert into invoices (order_id) values (42);
commit;
```

| To | Write |
|---|---|
| Wait for a message, 5 seconds at most | `select due from topic_wait('order_events', 'billing', 5)` |
| Go back to the start, or to a date | `select * from topic_seek('order_events', 'billing', 'start')`, or `'2026-12-01'` |
| See how far each consumer is | `select consumer, lag from topic_groups('order_events')` |
| Look at the messages as a table | `select * from order_events where key = '42'` |

Messages with the same key go to the same partition and keep their order. Two consumers of the same name share the partitions.

## Serve many readers: stream nodes

A database alone keeps its topics itself, and that is enough for many programs. When many programs read, or when messages must be readable while the database is down, give it [Dovy-Stream](../../stream/docs/overview.md) nodes:

```sh
dovy-db --data shop --stream node1:9092,node2:9092,node3:9092
```

The nodes are processes of their own. They get each message at the same position as in the database, any Kafka client reads them there, and they go on serving when the database stops.

## When the nodes have the message

You choose what a commit waits for.

| | `commit` (the default) | `later` |
|---|---|---|
| The commit succeeds when | the nodes have the messages too | the database has the transaction |
| No node can be reached | the transaction is rolled back, with the error `57P03` | it commits, and the nodes get the messages when they are back |
| Choose it when | a message nobody can read yet is a failure | the database must go on whatever happens to the nodes |

In both cases a message is sent if and only if its transaction commits, once, whatever crashes in between.

Say it for a topic, or for one transaction, which then decides for all it sends:

```sql
create topic audit with (delivery = 'later');

begin;
set local dovydb.delivery = 'later';
insert into order_events (key, value) values ('43', 'new');
commit;
```

In Dovy, on the method:

```dovy
@Transactional(delivery = Delivery.Later)
pub fun place(order: Order): Result<Unit> { ... }
```

A method that joins a transaction can make it wait for the nodes (`Delivery.Commit`). It cannot stop it from waiting.

## Watch the handover

```sql
select partition, next, handed_over, problem from topic_partitions('order_events');
```

`next` is the position the next message gets, `handed_over` how far the nodes are, and `problem` says why they are behind.

## How it works

You don't need this to use topics.

**With `commit`,** the server first asks the nodes to hold the messages, where no reader sees them. It then commits, and tells the nodes to show the messages or to drop them. The commit in the database's log is the only decision. If anything stops in between, the server asks the nodes what they still hold and looks each transaction up: committed ones are shown, the others dropped.

**With `later`,** the message is committed in the database with the other writes, and handed to the nodes afterwards, in order.

**Positions.** A message has the same position on both sides. Positions grow, but some may be missing: those of transactions that were refused.

**On a cluster of database servers,** each server does this for its own transactions. It reserves the partitions for the moment it takes. Messages other servers send meanwhile commit without waiting and get their positions right after. If the server stops, its reservation ends after 15 seconds, and until then nobody reads newer messages of those partitions from the database.

## Limits

- `commit` needs Dovy-Stream nodes. Kafka's own brokers cannot hold a message back, so with them only `later` works; the error says so.
- With `commit` and sign-in on the nodes, the user of `--stream-user` needs the right `ClusterAction` on their cluster, beside `Write` on the topics.
- With `commit`, create the topic in an earlier transaction than the first message.
- A topic can get more partitions, never fewer.
- One commit waits for the nodes about as long as one write to them takes. Transactions committed at the same time share that wait.
