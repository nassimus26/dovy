# `learn` against scikit-learn, 2026-12-16

Machine: Linux x86_64, 4 cores (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.1.1 (`--cpu native`); scikit-learn 1.10.0 (Python 3.13.18). Fit times are medians of 3 fits. Programs: `bench/ai/learn/`.

| Model | scikit-learn, 1 thread (ms) | Dovy, 1 thread (ms) | scikit-learn, 4 threads (ms) | Dovy, 4 threads (ms) | Score, Dovy | Score, scikit-learn |
|---|---|---|---|---|---|---|
| LinearRegression | 3.0 | 2.6 | 2.5 | 1.6 | 0.9995 | 0.9995 |
| Ridge | 2.4 | 2.6 | 1.4 | 1.6 | 0.9995 | 0.9995 |
| LogisticRegression | 14.4 | 15.5 | 10.0 | 10.3 | 0.7967 | 0.7967 |
| DecisionTreeClassifier | 88.7 | 98.4 | 85.8 | 95.7 | 0.7947 | 0.7960 |
| DecisionTreeRegressor | 70.8 | 76.2 | 64.1 | 80.1 | 0.5576 | 0.5758 |
| RandomForestClassifier | 1152.5 | 2056.7 | 372.2 | 499.5 | 0.9093 | 0.9087 |
| RandomForestRegressor | 2118.9 | 4161.5 | 513.6 | 1074.0 | 0.8420 | 0.8435 |
| KMeans | 7.7 | 10.3 | 5.0 | 9.5 | 0.9999 | 0.9999 |
