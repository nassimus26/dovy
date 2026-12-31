// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Richards in C#: main.dovy says what it is. Each kind of task is a sealed
// class with its own Run, and packets link to one another.

#nullable enable
using System;
using System.Runtime.CompilerServices;
using static Id;

static class Id
{
    public const int Idler = 0, Worker = 1, HandlerA = 2, HandlerB = 3, DeviceA = 4, DeviceB = 5;
}

[InlineArray(4)]
struct Data { int first; }

sealed class Packet(Packet? link, int identity, bool isWork)
{
    public Packet? Link = link;
    public int Identity = identity, Datum;
    public readonly bool IsWork = isWork;
    public Data Data;

    public static Packet? Chain(int n, int identity, bool isWork)
    {
        Packet? first = null;
        while (n-- > 0) first = new Packet(first, identity, isWork);
        return first;
    }

    public Packet AppendTo(Packet? queue)
    {
        Link = null;
        if (queue is null) return this;
        var last = queue;
        while (last.Link is { } next) last = next;
        last.Link = this;
        return queue;
    }
}

abstract class Work(Work? link, int identity, Packet? input)
{
    public readonly Work? Link = link;
    public readonly int Identity = identity, Priority = identity * 1000;
    public Packet? Input = input;
    public bool Pending = input is not null, Waiting = identity != Idler, Holding;

    /// What it does when it runs, with the packet it was given if it was
    /// waiting for one. The result is the task to go on with.
    public abstract Work? Run(Kernel k, Packet? packet);

    /// A number that tells what the task has seen.
    public virtual int Seen => 0;
}

sealed class Kernel
{
    public readonly Work[] Tasks = new Work[6];
    Work current = null!;
    public int Queued, Held;

    public Work Wait()
    {
        current.Waiting = true;
        return current;
    }

    public Work? Hold()
    {
        Held++;
        current.Holding = true;
        return current.Link;
    }

    public Work Release(int identity)
    {
        var t = Tasks[identity];
        t.Holding = false;
        return t.Priority > current.Priority ? t : current;
    }

    public Work Queue(Packet packet)
    {
        var t = Tasks[packet.Identity];
        Queued++;
        packet.Link = null;
        packet.Identity = current.Identity;
        if (t.Input is { } input)
        {
            packet.AppendTo(input);
            return current;
        }
        t.Input = packet;
        t.Pending = true;
        return t.Priority > current.Priority ? t : current;
    }

    public void Run()
    {
        Work? next = Tasks[DeviceB];
        while (next is { } t)
        {
            if (t.Holding || (t.Waiting && !t.Pending))
            {
                next = t.Link;
                continue;
            }
            Packet? packet = null;
            if (t.Waiting)
            {
                packet = t.Input!;
                t.Input = packet.Link;
                packet.Link = null;
                t.Pending = t.Input is not null;
                t.Waiting = false;
            }
            current = t;
            next = t.Run(this, packet);
        }
    }
}

sealed class IdleWork() : Work(null, Idler, null)
{
    int count = 10000, control = 1;

    public override Work? Run(Kernel k, Packet? packet)
    {
        if (--count == 0) return k.Hold();
        if ((control & 1) == 0)
        {
            control /= 2;
            return k.Release(DeviceA);
        }
        control = control / 2 ^ 53256;
        return k.Release(DeviceB);
    }
}

sealed class WorkerWork(Work link) : Work(link, Worker, Packet.Chain(2, Worker, true))
{
    int to = HandlerA, letter;

    public override int Seen => letter;

    public override Work? Run(Kernel k, Packet? packet)
    {
        if (packet is null) return k.Wait();
        to = to == HandlerA ? HandlerB : HandlerA;
        packet.Identity = to;
        packet.Datum = 0;
        for (int i = 0; i < 4; i++)
        {
            letter = letter == 26 ? 1 : letter + 1;
            packet.Data[i] = 64 + letter;
        }
        return k.Queue(packet);
    }
}

sealed class HandlerWork(Work link, int identity, int device) : Work(link, identity, Packet.Chain(3, device, false))
{
    Packet? works, devices;

    public override Work? Run(Kernel k, Packet? packet)
    {
        if (packet is not null)
        {
            if (packet.IsWork) works = packet.AppendTo(works);
            else devices = packet.AppendTo(devices);
        }
        if (works is not { } first) return k.Wait();
        int at = first.Datum;
        if (at >= 4)
        {
            works = first.Link;
            return k.Queue(first);
        }
        if (devices is not { } device) return k.Wait();
        devices = device.Link;
        device.Datum = first.Data[at];
        first.Datum = at + 1;
        return k.Queue(device);
    }
}

sealed class DeviceWork(Work link, int identity) : Work(link, identity, null)
{
    Packet? kept;
    int check;

    public override int Seen => check;

    public override Work? Run(Kernel k, Packet? packet)
    {
        if (packet is not null)
        {
            check = (check * 31 + packet.Datum) % 1000003;
            kept = packet;
            return k.Hold();
        }
        if (kept is not { } mine) return k.Wait();
        kept = null;
        return k.Queue(mine);
    }
}

static class Program
{
    static void Main(string[] args)
    {
        int size = args.Length > 0 ? int.Parse(args[0]) : 100;
        long queued = 0, held = 0, check = 0;
        for (int n = 0; n < size; n++)
        {
            var k = new Kernel();
            var t = k.Tasks;
            t[Idler] = new IdleWork();
            t[Worker] = new WorkerWork(t[Idler]);
            t[HandlerA] = new HandlerWork(t[Worker], HandlerA, DeviceA);
            t[HandlerB] = new HandlerWork(t[HandlerA], HandlerB, DeviceB);
            t[DeviceA] = new DeviceWork(t[HandlerB], DeviceA);
            t[DeviceB] = new DeviceWork(t[DeviceA], DeviceB);
            k.Run();
            queued += k.Queued;
            held += k.Held;
            check = (check * 31 + t[DeviceA].Seen * 1000L + t[DeviceB].Seen + t[Worker].Seen) % 1000000007;
        }
        Console.WriteLine($"{queued} {held} {check}");
    }
}
