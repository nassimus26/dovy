// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in Java, written as main.dovy is: an order book over the
// standard collections. The shelf is a HashMap from product name to its
// price and stock; SIZE orders from a Lehmer generator look their product
// up by name, sell from its stock or reject the order and take the
// product off the shelf, which the next order for it puts back. Sales go
// to a HashMap of revenue per name, a HashMap from customer to the
// ArrayList of their order totals, and a HashSet of (customer, product)
// pairs.

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;

public class Main {
    static final long PRODUCTS = 1000;

    static final class Product {
        final long price;
        long stock;

        Product(long price, long stock) {
            this.price = price;
            this.stock = stock;
        }
    }

    public static void main(String[] args) {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        long customers = size / 10 + 1;
        HashMap<String, Product> shelf = new HashMap<>();
        for (long k = 0; k < PRODUCTS; k++) shelf.put("sku-" + k, new Product(1 + k % 97, 50 + k % 50));
        HashMap<String, Long> revenue = new HashMap<>();
        HashMap<Long, List<Long>> orders = new HashMap<>();
        HashSet<Long> pairs = new HashSet<>();
        long rejected = 0, removed = 0, restocks = 0, x = 1;
        for (long n = 0; n < size; n++) {
            x = x * 48271 % 2147483647;
            long c = x % customers, k = x / 13 % PRODUCTS, qty = 1 + x / 7 % 5;
            String name = "sku-" + k;
            Product p = shelf.get(name);
            if (p == null) {
                shelf.put(name, new Product(1 + k % 97, 100));
                restocks++;
                continue;
            }
            if (p.stock < qty) {
                rejected++;
                shelf.remove(name);
                removed++;
                continue;
            }
            p.stock -= qty;
            long total = qty * p.price;
            revenue.merge(name, total, Long::sum);
            orders.computeIfAbsent(c, key -> new ArrayList<>()).add(total);
            pairs.add(c * PRODUCTS + k);
        }
        List<Map.Entry<String, Long>> ranked = new ArrayList<>(revenue.entrySet());
        ranked.sort((a, b) -> {
            int byRevenue = Long.compare(b.getValue(), a.getValue());
            return byRevenue != 0 ? byRevenue : a.getKey().compareTo(b.getKey());
        });
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < 3 && i < ranked.size(); i++)
            out.append(ranked.get(i).getKey()).append(' ').append(ranked.get(i).getValue()).append('\n');
        long best = -1, bestSpent = -1;
        for (var e : orders.entrySet()) {
            long spent = 0;
            for (long t : e.getValue()) spent += t;
            long c = e.getKey();
            if (spent > bestSpent || (spent == bestSpent && c < best)) {
                best = c;
                bestSpent = spent;
            }
        }
        List<Long> mine = new ArrayList<>(orders.get(best));
        Collections.sort(mine);
        long stockLeft = 0;
        for (Product p : shelf.values()) stockLeft += p.stock;
        out.append(orders.size()).append(' ').append(best).append(' ').append(bestSpent).append(' ')
                .append(mine.get(mine.size() / 2)).append('\n');
        out.append(pairs.size()).append(' ').append(rejected).append(' ').append(removed).append(' ')
                .append(restocks).append(' ').append(stockLeft);
        System.out.println(out);
    }
}
