# Clusters: keys that grow and keys at random

`run.py` inserts rows into a Dovy-DB cluster of 1, 3 and 5 nodes, one row a statement from 64 connections spread over the nodes, once with primary keys at random and once with keys that grow.

    python3 bench/cluster/run.py path/to/dovy-db [--nodes 1,3,5] [--cpus 0.5]

Each node is a container of its own on one computer, held to the same share of a processor (`--cpus`), with three copies of every row from three nodes on. It prints the inserts a second, how long one takes, and how much processor each node used.

What this shows, and what it does not:

- It shows how the work is shared between the nodes: whether one node carries most of it, and what a node more brings when processors are the limit.
- It does not show a real network (all messages stay in one computer) nor separate disks (all nodes write to the same one). On machines of their own, commits wait longer for the network and less for the disk. Read the figures against one another, not as what a cluster of machines reaches.

The [latest figures](../results/2026-12-29-dovy-db-vs-postgres-linux-x64.md): one node by itself inserts more than three or five do together, and on five nodes keys at random insert 1.7 times as fast as keys that grow.
