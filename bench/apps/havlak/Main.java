// Copyright 2011 Google Inc.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: Apache-2.0

// Havlak in Java: main.dovy says what it is. Blocks and nodes are known by
// their number, loops are objects, and a search uses again the lists of the
// one before.

import java.util.ArrayList;
import java.util.Arrays;

final class Main {
    static final int NONE = -1;

    // A list of numbers.
    static final class Ints {
        private static final int[] EMPTY = {};
        int[] items = EMPTY;
        int count = 0;

        void add(int x) {
            if (count == items.length) items = Arrays.copyOf(items, Math.max(4, 2 * count));
            items[count++] = x;
        }

        void addNew(int x) {
            for (int i = 0; i < count; i++) if (items[i] == x) return;
            add(x);
        }
    }

    static final class Graph {
        final ArrayList<Ints> in = new ArrayList<>(), out = new ArrayList<>();

        int count() { return in.size(); }

        void connect(int from, int to) {
            while (in.size() <= Math.max(from, to)) {
                in.add(new Ints());
                out.add(new Ints());
            }
            out.get(from).add(to);
            in.get(to).add(from);
        }

        int diamond(int start) {
            connect(start, start + 1);
            connect(start, start + 2);
            connect(start + 1, start + 3);
            connect(start + 2, start + 3);
            return start + 3;
        }

        int straight(int start) {
            connect(start, start + 1);
            return start + 1;
        }

        // A loop around two others, each around a diamond.
        int baseLoop(int from) {
            int header = straight(from);
            int first = diamond(header);
            int between = straight(first);
            int second = diamond(between);
            int footer = straight(second);
            connect(second, between);
            connect(first, header);
            connect(footer, from);
            return straight(footer);
        }

        void enlarge() {
            int n = 2;
            for (int i = 0; i < 10; i++) {
                connect(2, n + 1);
                n++;
                for (int j = 0; j < 10; j++) {
                    int top = n;
                    n = straight(n);
                    for (int k = 0; k < 5; k++) n = baseLoop(n);
                    int bottom = straight(n);
                    connect(n, top);
                    n = bottom;
                }
                connect(n, 1);
            }
        }
    }

    // A loop with the blocks and the loops in it.
    static final class Loop {
        final int header;
        final boolean reducible;
        final Ints blocks = new Ints();
        final ArrayList<Loop> children = new ArrayList<>(0);
        Loop parent;
        int nesting, depth;

        Loop(int header, boolean reducible) {
            this.header = header;
            this.reducible = reducible;
            if (header != NONE) blocks.add(header);
        }

        void setParent(Loop parent) {
            this.parent = parent;
            parent.children.add(this);
        }

        void nest(int depth) {
            this.depth = depth;
            for (Loop child : children) {
                child.nest(depth + 1);
                nesting = Math.max(nesting, child.nesting + 1);
            }
        }
    }

    // The loops found. The first is the root of all.
    static final class LoopGraph {
        final ArrayList<Loop> loops = new ArrayList<>();
        final Loop root = add(NONE, true);

        Loop add(int header, boolean reducible) {
            var loop = new Loop(header, reducible);
            loops.add(loop);
            return loop;
        }

        void nest() {
            for (Loop l : loops) if (l.parent == null && l != root) l.setParent(root);
            root.nest(0);
        }
    }

    enum Kind { NON_HEADER, REDUCIBLE, SELF, IRREDUCIBLE }

    // What is known of the blocks, by their number in a depth-first search.
    // Blocks of one loop become one: `parent` leads to the block that stands
    // for all.
    static final class Finder {
        final Graph graph;
        int[] number = {}, parent, block, last;
        Loop[] loop;
        Ints[] back, others;
        final Ints pool = new Ints();

        Finder(Graph graph) { this.graph = graph; }

        void prepare(int size) {
            if (number.length < size) {
                number = new int[size];
                parent = new int[size];
                block = new int[size];
                last = new int[size];
                loop = new Loop[size];
                back = new Ints[size];
                others = new Ints[size];
                Arrays.setAll(back, _ -> new Ints());
                Arrays.setAll(others, _ -> new Ints());
            }
            for (int i = 0; i < size; i++) {
                number[i] = NONE;
                block[i] = NONE;
                parent[i] = i;
                loop[i] = null;
                back[i].count = 0;
                others[i].count = 0;
            }
        }

        int search(int at, int current) {
            block[current] = at;
            number[at] = current;
            int id = current;
            Ints out = graph.out.get(at);
            for (int i = 0; i < out.count; i++) {
                int target = out.items[i];
                if (number[target] == NONE) id = search(target, id + 1);
            }
            last[current] = id;
            return id;
        }

        int find(int at) {
            int[] parent = this.parent;
            int root = at;
            while (parent[root] != root) root = parent[root];
            while (parent[at] != root) {
                int next = parent[at];
                parent[at] = root;
                at = next;
            }
            return root;
        }

        // An edge from a block below in the search's tree goes back, and the
        // others don't.
        void sortEdges(int size) {
            for (int w = 0; w < size; w++) {
                if (block[w] == NONE) continue;
                Ints in = graph.in.get(block[w]);
                for (int i = 0; i < in.count; i++) {
                    int v = number[in.items[i]];
                    if (v == NONE) continue;
                    if (w <= v && v <= last[w]) back[w].add(v);
                    else others[w].addNew(v);
                }
            }
        }

        void findLoops(LoopGraph found) {
            int size = graph.count();
            prepare(size);
            search(0, 0);
            sortEdges(size);

            // From the last block to the first, so that inner loops come
            // before the ones around them: goes up from the edges back to
            // `w`, and collects the body of its loop in `pool`.
            Ints pool = this.pool;
            for (int w = size - 1; w >= 0; w--) {
                if (block[w] == NONE) continue;
                var kind = Kind.NON_HEADER;
                pool.count = 0;
                Ints mine = back[w];
                for (int i = 0; i < mine.count; i++) {
                    int v = mine.items[i];
                    if (v != w) pool.add(find(v));
                    else kind = Kind.SELF;
                }
                if (pool.count > 0) kind = Kind.REDUCIBLE;
                for (int at = 0; at < pool.count; at++) {
                    Ints other = others[pool.items[at]];
                    for (int i = 0; i < other.count; i++) {
                        int y = find(other.items[i]);
                        if (y < w || y > last[w]) {
                            // Another way into the loop.
                            kind = Kind.IRREDUCIBLE;
                            others[w].addNew(y);
                        } else if (y != w) {
                            pool.addNew(y);
                        }
                    }
                }
                if (kind == Kind.NON_HEADER) continue;
                Loop made = found.add(block[w], kind != Kind.IRREDUCIBLE);
                loop[w] = made;
                for (int i = 0; i < pool.count; i++) {
                    int node = pool.items[i];
                    parent[node] = w;
                    if (loop[node] != null) loop[node].setParent(made);
                    else made.blocks.add(block[node]);
                }
            }
        }
    }

    static long mix(long check, long n) { return (check * 31 + n) % 1000000007; }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 50;
        var graph = new Graph();
        graph.baseLoop(0);
        graph.connect(0, 2);
        var finder = new Finder(graph);
        var all = new LoopGraph();
        for (int i = 0; i < 30 * size; i++) finder.findLoops(all);
        graph.enlarge();
        finder.findLoops(all);
        long again = 0;
        for (int i = 0; i < size; i++) {
            var loops = new LoopGraph();
            finder.findLoops(loops);
            again += loops.loops.size();
        }
        all.nest();
        long check = 0;
        for (var l : all.loops) {
            check = mix(check, l.depth * 10 + l.nesting);
            check = mix(check, l.blocks.count * 100 + l.children.size());
            check = mix(check, l.header * 2 + (l.reducible ? 1 : 0));
        }
        System.out.println(all.loops.size() + " " + graph.count() + " " + again + " " + all.root.nesting + " " + check);
    }
}
