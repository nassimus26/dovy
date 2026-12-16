# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The scikit-learn side of the `learn` comparison: writes the datasets as
.npy files to the folder given, fits each model on them and prints one
line per model: its name, the median fit time in ms and its score on the
held-out rows (accuracy, R² or, for k-means, the adjusted Rand index
against the true blobs). learn.dovy prints the same lines for the same
data. LEARN_THREADS sets n_jobs and the BLAS/OpenMP threads."""
import json, os, sys, time
import numpy as np
from sklearn.datasets import make_classification, make_regression, make_blobs
from sklearn.linear_model import LinearRegression, Ridge, LogisticRegression
from sklearn.tree import DecisionTreeClassifier, DecisionTreeRegressor
from sklearn.ensemble import RandomForestClassifier, RandomForestRegressor
from sklearn.cluster import KMeans
from sklearn.preprocessing import StandardScaler
from sklearn.metrics import accuracy_score, r2_score, adjusted_rand_score

out = sys.argv[1] if len(sys.argv) > 1 else "target/learn-data"
os.makedirs(out, exist_ok=True)
threads = int(os.environ.get("LEARN_THREADS", "1"))
from threadpoolctl import threadpool_limits
threadpool_limits(threads)

def save(name, a):
    np.save(f"{out}/{name}.npy", np.ascontiguousarray(a, dtype=np.float64))

x, y = make_classification(n_samples=6000, n_features=20, n_informative=10, n_classes=3, random_state=1)
r, t = make_regression(n_samples=6000, n_features=20, n_informative=12, noise=5.0, random_state=2)
b, bl = make_blobs(n_samples=20000, n_features=8, centers=6, cluster_std=1.5, random_state=3)
x = StandardScaler().fit_transform(x)
split = 4500
for name, a in [("cx", x[:split]), ("cy", y[:split]), ("ctx", x[split:]), ("cty", y[split:]),
                ("rx", r[:split]), ("ry", t[:split]), ("rtx", r[split:]), ("rty", t[split:]),
                ("bx", b), ("by", bl)]:
    save(name, a)

def timed(make, fit_x, fit_y, test_x, test_y, scorer, runs=3):
    times = []
    for _ in range(runs):
        m = make()
        s = time.perf_counter()
        m.fit(fit_x, fit_y)
        times.append((time.perf_counter() - s) * 1000)
    return sorted(times)[len(times) // 2], scorer(test_y, m.predict(test_x))

results = {}
c = (x[:split], y[:split], x[split:], y[split:], accuracy_score)
g = (r[:split], t[:split], r[split:], t[split:], r2_score)
models = [
    ("LinearRegression", lambda: LinearRegression(), g),
    ("Ridge", lambda: Ridge(alpha=1.0), g),
    ("LogisticRegression", lambda: LogisticRegression(alpha=1.0, max_iter=200), c),
    ("DecisionTreeClassifier", lambda: DecisionTreeClassifier(random_state=0), c),
    ("DecisionTreeRegressor", lambda: DecisionTreeRegressor(max_depth=12, random_state=0), g),
    ("RandomForestClassifier", lambda: RandomForestClassifier(n_estimators=100, n_jobs=threads, random_state=0), c),
    ("RandomForestRegressor", lambda: RandomForestRegressor(n_estimators=50, max_depth=12, n_jobs=threads, random_state=0), g),
]
for name, make, (fx, fy, tx, ty, scorer) in models:
    ms, score = timed(make, fx, fy, tx, ty, scorer)
    results[name] = (ms, score)
times = []
for _ in range(3):
    km = KMeans(n_clusters=6, n_init=1, random_state=0)
    s = time.perf_counter()
    km.fit(b)
    times.append((time.perf_counter() - s) * 1000)
results["KMeans"] = (sorted(times)[1], adjusted_rand_score(bl, km.labels_))
for name, (ms, score) in results.items():
    print(f"{name} {ms:.2f} {score:.4f}")
