// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in C#, written as main.dovy is: an order book over the
// standard collections. The shelf is a Dictionary from product name to
// its price and stock; SIZE orders from a Lehmer generator look their
// product up by name, sell from its stock or reject the order and take
// the product off the shelf, which the next order for it puts back. Sales
// go to a Dictionary of revenue per name, a Dictionary from customer to
// the List of their order totals, and a HashSet of (customer, product)
// pairs.

using System;
using System.Collections.Generic;
using System.Linq;

const long Products = 1000;

long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
long customers = size / 10 + 1;
var shelf = new Dictionary<string, Product>();
for (long k = 0; k < Products; k++) shelf["sku-" + k] = new Product(1 + k % 97, 50 + k % 50);
var revenue = new Dictionary<string, long>();
var orders = new Dictionary<long, List<long>>();
var pairs = new HashSet<long>();
long rejected = 0, removed = 0, restocks = 0, x = 1;
for (long n = 0; n < size; n++)
{
    x = x * 48271 % 2147483647;
    long c = x % customers, k = x / 13 % Products, qty = 1 + x / 7 % 5;
    string name = "sku-" + k;
    if (!shelf.TryGetValue(name, out var p))
    {
        shelf[name] = new Product(1 + k % 97, 100);
        restocks++;
        continue;
    }
    if (p.Stock < qty)
    {
        rejected++;
        shelf.Remove(name);
        removed++;
        continue;
    }
    p.Stock -= qty;
    long total = qty * p.Price;
    revenue[name] = revenue.GetValueOrDefault(name) + total;
    if (!orders.TryGetValue(c, out var mineOrders)) orders[c] = mineOrders = new List<long>();
    mineOrders.Add(total);
    pairs.Add(c * Products + k);
}
var ranked = revenue.ToList();
ranked.Sort((a, b) =>
{
    int byRevenue = b.Value.CompareTo(a.Value);
    return byRevenue != 0 ? byRevenue : string.CompareOrdinal(a.Key, b.Key);
});
foreach (var (name, r) in ranked.Take(3)) Console.WriteLine($"{name} {r}");
long best = -1, bestSpent = -1;
foreach (var (c, totals) in orders)
{
    long spent = 0;
    foreach (long t in totals) spent += t;
    if (spent > bestSpent || (spent == bestSpent && c < best))
    {
        best = c;
        bestSpent = spent;
    }
}
var mine = new List<long>(orders[best]);
mine.Sort();
long stockLeft = 0;
foreach (var p in shelf.Values) stockLeft += p.Stock;
Console.WriteLine($"{orders.Count} {best} {bestSpent} {mine[mine.Count / 2]}");
Console.WriteLine($"{pairs.Count} {rejected} {removed} {restocks} {stockLeft}");

sealed class Product(long price, long stock)
{
    public long Price = price;
    public long Stock = stock;
}
