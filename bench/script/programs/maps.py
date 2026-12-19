def bench(n):
    m = {}
    for i in range(n):
        m[i] = i * 3
    s = 0
    for i in range(n):
        s += m.get(i, 0)
    return s
