# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# collections: Counter with most_common and arithmetic, defaultdict of
# lists, a bounded deque, and OrderedDict's move_to_end.

from collections import Counter, OrderedDict, defaultdict, deque

words = "the cat and the hat and the bat".split()
counts = Counter(words)
print(counts.most_common(2), counts["dog"], sum(counts.values()))
more = Counter(["cat", "dog", "dog"])
print(sorted((counts + more).items()))
by_initial = defaultdict(list)
for w in words:
    by_initial[w[0]].append(w)
print(dict(by_initial))
recent = deque(maxlen=3)
for n in range(1, 7):
    recent.append(n)
recent.appendleft(0)
print(list(recent), recent.popleft(), list(recent))
lru = OrderedDict(a=1, b=2, c=3)
lru.move_to_end("a")
lru.popitem(last=False)
print(list(lru.items()))
