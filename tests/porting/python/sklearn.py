# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# scikit-learn as Dovy's native `learn` package: the same estimators,
# transformers, pipeline, cross-validation and metrics, with fit,
# predict, predict_proba, score and transform as fit, predict,
# predictProba, score and transform. NumPy arrays become Tensor<f64>;
# keyword parameters keep their meaning under camelCase names (max_depth
# is maxDepth, n_clusters is clusters, n_init is starts, alpha stays
# alpha).
# requires: sklearn

import numpy as np
from sklearn.cluster import KMeans
from sklearn.linear_model import LinearRegression, LogisticRegression, Ridge
from sklearn.metrics import accuracy_score, confusion_matrix, mean_squared_error, r2_score
from sklearn.model_selection import KFold, cross_val_score
from sklearn.pipeline import make_pipeline
from sklearn.preprocessing import MinMaxScaler, StandardScaler
from sklearn.tree import DecisionTreeClassifier

# Flat sizes and prices: price = 3 * area + 50 * rooms + 20, nearly.
houses = np.array([[50, 1], [60, 2], [70, 2], [80, 3], [95, 3], [110, 4], [120, 4], [140, 5]], dtype=float)
prices = np.array([221.0, 300.0, 329.0, 412.0, 456.0, 549.0, 581.0, 668.0])

model = LinearRegression().fit(houses, prices)
print(f"{model.coef_[0]:.3f} {model.coef_[1]:.3f} {model.intercept_:.3f}")
print(f"r2 {r2_score(prices, model.predict(houses)):.4f}, mse {mean_squared_error(prices, model.predict(houses)):.3f}")
print(f"ridge {Ridge(alpha=10.0).fit(houses, prices).predict(np.array([[100.0, 3.0]]))[0]:.3f}")

# Two kinds of iris-like flowers by petal length and width.
petals = np.array([[1.4, 0.2], [1.3, 0.2], [1.5, 0.3], [1.7, 0.4], [1.6, 0.2], [4.7, 1.4], [4.5, 1.5],
                   [4.9, 1.5], [4.0, 1.3], [4.6, 1.5], [5.1, 1.9], [5.9, 2.1], [5.6, 1.8], [6.1, 2.3]], dtype=float)
kinds = np.array([0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 2, 2], dtype=float)

pipeline = make_pipeline(StandardScaler(), LogisticRegression())
pipeline.fit(petals, kinds)
print(f"pipeline accuracy {pipeline.score(petals, kinds):.3f}")
print("predicted", [int(k) for k in pipeline.predict(np.array([[1.5, 0.25], [4.4, 1.4], [6.0, 2.2]]))])

tree = DecisionTreeClassifier(max_depth=2).fit(petals, kinds)
print("tree", [int(k) for k in tree.predict(petals)])
print("confusion", confusion_matrix(kinds, tree.predict(petals)).tolist())
print(f"accuracy {accuracy_score(kinds, tree.predict(petals)):.3f}")

scores = cross_val_score(DecisionTreeClassifier(max_depth=2), petals, kinds, cv=KFold(n_splits=2))
print("folds", [f"{s:.3f}" for s in scores])

clusters = KMeans(n_clusters=3, n_init=10, random_state=0).fit(petals)
print(f"inertia {clusters.inertia_:.3f}")

scaled = MinMaxScaler().fit_transform(houses)
print("scaled", [f"{v:.3f}" for v in scaled[1]])
