# Havlak

Finds the loops of a program from its control flow graph, with the algorithm
that Paul Havlak published in 1997. It measures lists of lists, sets kept as
short lists, recursion, and many objects that live for one search only.

Robert Hundt of Google wrote it to compare languages. These versions come from
the one in [Are We Fast Yet?](https://github.com/smarr/are-we-fast-yet), and
stay under its license, Apache 2.0 (`LICENSE-APACHE` at the root of the
repository).

What was changed:

- written for each language, with its own lists in place of the benchmark's;
- blocks and nodes are known by their number, not looked up in a dictionary;
- a union-find search links every node it passed to the root it found;
- a search may use again the memory of the one before;
- the size counts the searches of the large graph, and the small one is
  searched 30 times as often;
- the output has a check of every loop kept, not only their number.

Size 50 gives 6102 loops and 5213 blocks, as the original does with 1500
searches of the small graph.
