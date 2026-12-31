// Copyright 2011 Google Inc.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: Apache-2.0

// Havlak in C#: main.dovy says what it is. Blocks and nodes are known by
// their number, loops are objects, and a search uses again the lists of the
// one before.

#nullable enable

using System;
using System.Collections.Generic;

const long Mod = 1000000007;

int size = args.Length > 0 ? int.Parse(args[0]) : 50;
var graph = new Graph();
graph.BaseLoop(0);
graph.Connect(0, 2);
var finder = new Finder(graph);
var all = new LoopGraph();
for (int i = 0; i < 30 * size; i++) finder.FindLoops(all);
graph.Enlarge();
finder.FindLoops(all);
long again = 0;
for (int i = 0; i < size; i++)
{
    var loops = new LoopGraph();
    finder.FindLoops(loops);
    again += loops.Loops.Count;
}
all.Nest();
long check = 0;
foreach (var l in all.Loops)
{
    check = (check * 31 + l.Depth * 10 + l.Nesting) % Mod;
    check = (check * 31 + l.Blocks.Count * 100 + l.Children.Count) % Mod;
    check = (check * 31 + l.Header * 2 + (l.Reducible ? 1 : 0)) % Mod;
}
Console.WriteLine($"{all.Loops.Count} {graph.Blocks.Count} {again} {all.Root.Nesting} {check}");

sealed class BasicBlock
{
    public readonly List<int> In = new(), Out = new();
}

sealed class Graph
{
    public readonly List<BasicBlock> Blocks = new();

    public void Connect(int from, int to)
    {
        while (Blocks.Count <= Math.Max(from, to)) Blocks.Add(new BasicBlock());
        Blocks[from].Out.Add(to);
        Blocks[to].In.Add(from);
    }

    int Diamond(int start)
    {
        Connect(start, start + 1);
        Connect(start, start + 2);
        Connect(start + 1, start + 3);
        Connect(start + 2, start + 3);
        return start + 3;
    }

    int Straight(int start)
    {
        Connect(start, start + 1);
        return start + 1;
    }

    // A loop around two others, each around a diamond.
    public int BaseLoop(int from)
    {
        int header = Straight(from);
        int first = Diamond(header);
        int between = Straight(first);
        int second = Diamond(between);
        int footer = Straight(second);
        Connect(second, between);
        Connect(first, header);
        Connect(footer, from);
        return Straight(footer);
    }

    public void Enlarge()
    {
        int n = 2;
        for (int i = 0; i < 10; i++)
        {
            Connect(2, n + 1);
            n++;
            for (int j = 0; j < 10; j++)
            {
                int top = n;
                n = Straight(n);
                for (int k = 0; k < 5; k++) n = BaseLoop(n);
                int bottom = Straight(n);
                Connect(n, top);
                n = bottom;
            }
            Connect(n, 1);
        }
    }
}

// A loop with the blocks and the loops in it.
sealed class Loop(int header, bool reducible)
{
    public readonly int Header = header;
    public readonly bool Reducible = reducible;
    public readonly List<int> Blocks = header == Finder.None ? new() : new(4) { header };
    public readonly List<Loop> Children = new();
    public Loop? Parent;
    public int Nesting, Depth;

    public void SetParent(Loop parent)
    {
        Parent = parent;
        parent.Children.Add(this);
    }

    public void Nest(int depth)
    {
        Depth = depth;
        foreach (var child in Children)
        {
            child.Nest(depth + 1);
            Nesting = Math.Max(Nesting, child.Nesting + 1);
        }
    }
}

// The loops found. The first is the root of all.
sealed class LoopGraph
{
    public readonly List<Loop> Loops = new();
    public readonly Loop Root;

    public LoopGraph() => Root = Add(Finder.None, true);

    public Loop Add(int header, bool reducible)
    {
        var loop = new Loop(header, reducible);
        Loops.Add(loop);
        return loop;
    }

    public void Nest()
    {
        foreach (var l in Loops)
            if (l.Parent == null && l != Root) l.SetParent(Root);
        Root.Nest(0);
    }
}

enum Kind { NonHeader, Reducible, Self, Irreducible }

// What is known of a block, by its number in the depth-first search. Blocks
// of one loop become one: `Parent` leads to the block that stands for all.
struct Node
{
    public int Parent, Block, Last;
    public Loop? Loop;
    public List<int> Back, Others;
}

sealed class Finder(Graph graph)
{
    public const int None = -1;

    int[] number = [];
    Node[] nodes = [];
    readonly List<int> pool = new();

    void Prepare(int size)
    {
        if (nodes.Length < size)
        {
            number = new int[size];
            nodes = new Node[size];
            foreach (ref var n in nodes.AsSpan())
            {
                n.Back = new();
                n.Others = new();
            }
        }
        Array.Fill(number, None);
        for (int i = 0; i < nodes.Length; i++)
        {
            ref var n = ref nodes[i];
            n.Parent = i;
            n.Block = None;
            n.Loop = null;
            n.Back.Clear();
            n.Others.Clear();
        }
    }

    int Search(int block, int current)
    {
        nodes[current].Block = block;
        number[block] = current;
        int last = current;
        foreach (int target in graph.Blocks[block].Out)
            if (number[target] == None) last = Search(target, last + 1);
        nodes[current].Last = last;
        return last;
    }

    int Find(int at)
    {
        var nodes = this.nodes;
        int root = at;
        while (nodes[root].Parent != root) root = nodes[root].Parent;
        while (nodes[at].Parent != root) (at, nodes[at].Parent) = (nodes[at].Parent, root);
        return root;
    }

    static void AddNew(List<int> list, int x)
    {
        if (!list.Contains(x)) list.Add(x);
    }

    // An edge from a block below in the search's tree goes back, and the
    // others don't.
    void SortEdges()
    {
        for (int w = 0; w < nodes.Length; w++)
        {
            ref var n = ref nodes[w];
            if (n.Block == None) continue;
            foreach (int from in graph.Blocks[n.Block].In)
            {
                int v = number[from];
                if (v == None) continue;
                if (w <= v && v <= n.Last) n.Back.Add(v);
                else AddNew(n.Others, v);
            }
        }
    }

    public void FindLoops(LoopGraph found)
    {
        Prepare(graph.Blocks.Count);
        Search(0, 0);
        SortEdges();

        // From the last block to the first, so that inner loops come before
        // the ones around them: goes up from the edges back to `w`, and
        // collects the body of its loop in `pool`.
        for (int w = nodes.Length - 1; w >= 0; w--)
        {
            ref var head = ref nodes[w];
            if (head.Block == None) continue;
            var kind = Kind.NonHeader;
            pool.Clear();
            foreach (int v in head.Back)
            {
                if (v != w) pool.Add(Find(v));
                else kind = Kind.Self;
            }
            if (pool.Count > 0) kind = Kind.Reducible;
            for (int at = 0; at < pool.Count; at++)
            {
                foreach (int other in nodes[pool[at]].Others)
                {
                    int y = Find(other);
                    if (y < w || y > head.Last)
                    {
                        // Another way into the loop.
                        kind = Kind.Irreducible;
                        AddNew(head.Others, y);
                    }
                    else if (y != w)
                    {
                        AddNew(pool, y);
                    }
                }
            }
            if (kind == Kind.NonHeader) continue;
            var loop = found.Add(head.Block, kind != Kind.Irreducible);
            head.Loop = loop;
            foreach (int i in pool)
            {
                ref var n = ref nodes[i];
                n.Parent = w;
                if (n.Loop != null) n.Loop.SetParent(loop);
                else loop.Blocks.Add(n.Block);
            }
        }
    }
}
