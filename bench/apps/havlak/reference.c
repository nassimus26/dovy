// Copyright 2011 Google Inc.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: Apache-2.0

// Havlak in C: main.dovy says what it is. What a search makes lives in one
// block of memory, which the next search uses again.

#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { UNVISITED = -1, NONE = -1, MOD = 1000000007 };

static void *need(void *p) {
    if (!p) exit(1);
    return p;
}

// Memory that is given back all at once.
typedef struct Block { struct Block *next; size_t size; char data[]; } Block;
typedef struct { Block *first, *now; size_t used; } Arena;

static void *take(Arena *a, size_t n) {
    n = (n + 15) & ~(size_t)15;
    if (!a->now || a->used + n > a->now->size) {
        Block *next = a->now ? a->now->next : a->first;
        if (!next || next->size < n) {
            size_t size = n > 1 << 20 ? n : 1 << 20;
            Block *b = need(malloc(sizeof(Block) + size));
            b->size = size;
            b->next = next;
            if (a->now) a->now->next = b;
            else a->first = b;
            next = b;
        }
        a->now = next;
        a->used = 0;
    }
    void *p = a->now->data + a->used;
    a->used += n;
    return p;
}

static void reset(Arena *a) { a->now = NULL; a->used = 0; }

static void drop(Arena *a) {
    for (Block *b = a->first, *next; b; b = next) {
        next = b->next;
        free(b);
    }
}

typedef struct { int *p, n, cap; } List;

static void add(Arena *a, List *l, int v) {
    if (l->n == l->cap) {
        int cap = l->cap ? l->cap * 2 : 4;
        int *p = take(a, cap * sizeof(int));
        if (l->n) memcpy(p, l->p, l->n * sizeof(int));
        l->p = p;
        l->cap = cap;
    }
    l->p[l->n++] = v;
}

static bool has(const List *l, int v) {
    for (int i = 0; i < l->n; i++)
        if (l->p[i] == v) return true;
    return false;
}

static void add_new(Arena *a, List *l, int v) {
    if (!has(l, v)) add(a, l, v);
}

// The control flow graph: basic blocks known by their number.
typedef struct { List in, out; } BasicBlock;
typedef struct { Arena arena; BasicBlock *blocks; int count, cap; } Graph;

static void node(Graph *g, int name) {
    while (name >= g->cap) {
        g->cap *= 2;
        g->blocks = need(realloc(g->blocks, g->cap * sizeof(BasicBlock)));
    }
    while (g->count <= name) g->blocks[g->count++] = (BasicBlock){0};
}

static void connect(Graph *g, int from, int to) {
    node(g, from);
    node(g, to);
    add(&g->arena, &g->blocks[from].out, to);
    add(&g->arena, &g->blocks[to].in, from);
}

// The loops found, each with the blocks and the loops in it. Loop 0 is the
// root of all.
typedef struct {
    List blocks, children;
    int header, parent, nesting, depth;
    bool reducible;
} Loop;
typedef struct { Arena *arena; Loop *loops; int count, cap; } LoopGraph;

static int new_loop(LoopGraph *g, int header, bool reducible) {
    if (g->count == g->cap) {
        Loop *loops = take(g->arena, 2 * g->cap * sizeof(Loop));
        memcpy(loops, g->loops, g->count * sizeof(Loop));
        g->loops = loops;
        g->cap *= 2;
    }
    Loop *l = &g->loops[g->count];
    *l = (Loop){.header = header, .parent = NONE, .reducible = reducible};
    if (header != NONE) add(g->arena, &l->blocks, header);
    return g->count++;
}

static LoopGraph loop_graph(Arena *a) {
    LoopGraph g = {.arena = a, .cap = 64};
    g.loops = take(a, g.cap * sizeof(Loop));
    new_loop(&g, NONE, true);
    return g;
}

static void set_parent(LoopGraph *g, int loop, int parent) {
    g->loops[loop].parent = parent;
    add(g->arena, &g->loops[parent].children, loop);
}

static void nest_from(LoopGraph *g, int loop, int depth) {
    Loop *l = &g->loops[loop];
    l->depth = depth;
    for (int i = 0; i < l->children.n; i++) {
        int child = l->children.p[i];
        nest_from(g, child, depth + 1);
        int nesting = g->loops[child].nesting + 1;
        if (nesting > l->nesting) l->nesting = nesting;
    }
}

static void nest(LoopGraph *g) {
    for (int i = 1; i < g->count; i++)
        if (g->loops[i].parent == NONE) set_parent(g, i, 0);
    nest_from(g, 0, 0);
}

typedef enum { NON_HEADER, REDUCIBLE, SELF, IRREDUCIBLE, DEAD } Type;

// What is known of a block, by its number in the depth-first search. Blocks
// of one loop become one: `parent` leads to the block that stands for all.
typedef struct {
    int parent, block, loop, header, last;
    Type type;
    List back, other;
} Node;

typedef struct { const Graph *graph; Node *nodes; int *number; } Finder;

static bool is_ancestor(const Finder *f, int w, int v) { return w <= v && v <= f->nodes[w].last; }

static int search(Finder *f, int block, int current) {
    f->nodes[current].parent = current;
    f->nodes[current].block = block;
    f->number[block] = current;
    int last = current;
    const List *out = &f->graph->blocks[block].out;
    for (int i = 0; i < out->n; i++)
        if (f->number[out->p[i]] == UNVISITED) last = search(f, out->p[i], last + 1);
    f->nodes[current].last = last;
    return last;
}

static int find(Node *nodes, int at) {
    int root = at;
    while (nodes[root].parent != root) root = nodes[root].parent;
    while (nodes[at].parent != root) {
        int next = nodes[at].parent;
        nodes[at].parent = root;
        at = next;
    }
    return root;
}

static void find_loops(const Graph *graph, LoopGraph *loops, Arena *a) {
    int size = graph->count;
    Node *nodes = take(a, size * sizeof(Node));
    Finder f = {graph, nodes, take(a, size * sizeof(int))};
    for (int i = 0; i < size; i++) {
        nodes[i] = (Node){.block = NONE, .loop = NONE};
        f.number[i] = UNVISITED;
    }
    search(&f, 0, 0);

    // An edge from a block below in the search's tree goes back, and the
    // others don't.
    for (int w = 0; w < size; w++) {
        if (nodes[w].block == NONE) {
            nodes[w].type = DEAD;
            continue;
        }
        const List *in = &graph->blocks[nodes[w].block].in;
        for (int i = 0; i < in->n; i++) {
            int v = f.number[in->p[i]];
            if (v == UNVISITED) continue;
            if (is_ancestor(&f, w, v)) add(a, &nodes[w].back, v);
            else add_new(a, &nodes[w].other, v);
        }
    }

    // From the last block to the first, so that inner loops come before the
    // ones around them: goes up from the edges back to `w`, and collects the
    // body of its loop in `pool`.
    List pool = {0};
    for (int w = size - 1; w >= 0; w--) {
        Node *head = &nodes[w];
        if (head->block == NONE) continue;
        pool.n = 0;
        for (int i = 0; i < head->back.n; i++) {
            int v = head->back.p[i];
            if (v != w) add(a, &pool, find(nodes, v));
            else head->type = SELF;
        }
        if (pool.n > 0) head->type = REDUCIBLE;
        for (int at = 0; at < pool.n; at++) {
            const List *other = &nodes[pool.p[at]].other;
            for (int i = 0; i < other->n; i++) {
                int y = find(nodes, other->p[i]);
                if (!is_ancestor(&f, w, y)) {
                    // Another way into the loop.
                    head->type = IRREDUCIBLE;
                    add_new(a, &head->other, y);
                } else if (y != w) {
                    add_new(a, &pool, y);
                }
            }
        }
        if (pool.n > 0 || head->type == SELF) {
            int loop = new_loop(loops, head->block, head->type != IRREDUCIBLE);
            head->loop = loop;
            for (int i = 0; i < pool.n; i++) {
                Node *n = &nodes[pool.p[i]];
                n->header = w;
                n->parent = w;
                if (n->loop != NONE) set_parent(loops, n->loop, loop);
                else add(loops->arena, &loops->loops[loop].blocks, n->block);
            }
        }
    }
}

static int diamond(Graph *g, int start) {
    connect(g, start, start + 1);
    connect(g, start, start + 2);
    connect(g, start + 1, start + 3);
    connect(g, start + 2, start + 3);
    return start + 3;
}

static int straight(Graph *g, int start) {
    connect(g, start, start + 1);
    return start + 1;
}

// A loop around two others, each around a diamond.
static int base_loop(Graph *g, int from) {
    int header = straight(g, from);
    int first = diamond(g, header);
    int between = straight(g, first);
    int second = diamond(g, between);
    int footer = straight(g, second);
    connect(g, second, between);
    connect(g, first, header);
    connect(g, footer, from);
    return straight(g, footer);
}

static void large_graph(Graph *g) {
    int n = 2;
    for (int i = 0; i < 10; i++) {
        connect(g, 2, n + 1);
        n++;
        for (int j = 0; j < 10; j++) {
            int top = n;
            n = straight(g, n);
            for (int k = 0; k < 5; k++) n = base_loop(g, n);
            int bottom = straight(g, n);
            connect(g, n, top);
            n = bottom;
        }
        connect(g, n, 1);
    }
}

static long mix(long check, long n) { return (check * 31 + n) % MOD; }

int main(int argc, char **argv) {
    int size = argc > 1 ? atoi(argv[1]) : 50;
    Graph g = {.cap = 64};
    g.blocks = need(malloc(g.cap * sizeof(BasicBlock)));
    base_loop(&g, 0);
    connect(&g, 0, 2);
    Arena kept = {0}, scratch = {0};
    LoopGraph all = loop_graph(&kept);
    for (int i = 0; i < 30 * size; i++) {
        reset(&scratch);
        find_loops(&g, &all, &scratch);
    }
    large_graph(&g);
    reset(&scratch);
    find_loops(&g, &all, &scratch);
    long found = 0;
    for (int i = 0; i < size; i++) {
        reset(&scratch);
        LoopGraph loops = loop_graph(&scratch);
        find_loops(&g, &loops, &scratch);
        found += loops.count;
    }
    nest(&all);
    long check = 0;
    for (int i = 0; i < all.count; i++) {
        const Loop *l = &all.loops[i];
        check = mix(check, l->depth * 10 + l->nesting);
        check = mix(check, l->blocks.n * 100 + l->children.n);
        check = mix(check, l->header * 2 + l->reducible);
    }
    printf("%d %d %ld %d %ld\n", all.count, g.count, found, all.loops[0].nesting, check);
    drop(&kept);
    drop(&scratch);
    drop(&g.arena);
    free(g.blocks);
}
