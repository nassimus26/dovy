def bench(n):
    xs = []
    for i in range(n):
        xs.append(i * i % 1000)
    s = 0
    for x in xs:
        s += x
    return s
