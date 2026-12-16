# `learn` against scikit-learn, 2026-12-16

Machine: Linux x86_64, 4 cores (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.1.1 (`--cpu native`); scikit-learn 1.10.0 (Python 3.13.18). Fit times are medians of 3 fits. Programs: `bench/ai/learn/`.

| Model | scikit-learn, 1 thread (ms) | Dovy, 1 thread (ms) | scikit-learn, 4 threads (ms) | Dovy, 4 threads (ms) | Score, Dovy | Score, scikit-learn |
|---|---|---|---|---|---|---|
| LinearRegression | 1.9 | 1.4 | 2.3 | 1.4 | 0.9995 | 0.9995 |
| Ridge | 1.2 | 1.3 | 1.2 | 1.5 | 0.9995 | 0.9995 |
| LogisticRegression | 8.4 | 9.7 | 8.4 | 9.3 | 0.7967 | 0.7967 |
| DecisionTreeClassifier | 78.9 | 32.3 | 75.0 | 31.3 | 0.7947 | 0.7960 |
| DecisionTreeRegressor | 61.9 | 29.4 | 56.6 | 29.6 | 0.5576 | 0.5758 |
| RandomForestClassifier | 1076.7 | 1678.5 | 336.2 | 443.3 | 0.9093 | 0.9087 |
| RandomForestRegressor | 1713.0 | 1641.6 | 497.3 | 454.7 | 0.8420 | 0.8435 |
| KMeans | 5.3 | 8.4 | 6.5 | 10.8 | 0.9999 | 0.9999 |
