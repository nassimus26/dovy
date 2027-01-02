# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Writes scikit-learn's own results into the conformance tests of `learn`
(tests/conformance/run/learn_*.dovy), between their two `Reference` lines.

  python3 tests/learn/reference.py [topic ...]

Needs scikit-learn 1.10. The tests themselves need no Python.
"""
import os
import sys
import warnings

import numpy as np

warnings.filterwarnings("ignore")
RUN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "conformance", "run")
TOPICS = {}


def topic(f):
    TOPICS[f.__name__] = f
    return f


def data(n, d, seed, kinds=3, spread=1.0):
    """Samples around one centre per class, rounded to 3 decimals."""
    r = np.random.RandomState(seed)
    y = np.arange(n) % kinds
    c = r.normal(size=(kinds, d)) * 1.5
    return np.round(c[y] + spread * r.normal(size=(n, d)), 3), y.astype(float)


def line(n, d, seed, noise=0.3):
    """Samples and a target that some of their features make."""
    r = np.random.RandomState(seed)
    x = np.round(r.normal(size=(n, d)), 3)
    w = np.where(np.arange(d) % 2 == 0, np.arange(d) + 1.0, 0.0)
    return x, np.round(x @ w + 0.5 + noise * r.normal(size=n), 3)


def number(v):
    v = float(v)
    if np.isnan(v):
        return "0.0 / 0.0"
    text = f"{v:.10g}"
    return text if any(c in text for c in ".e") else text + ".0"


def write(name, values):
    path = os.path.join(RUN, f"learn_{name}.dovy")
    with open(path, encoding="utf-8") as f:
        text = f.read()
    start, end = "// --- Reference\n", "// --- End of reference\n"
    lines = []
    for key, value in values.items():
        flat = np.asarray(value, dtype=float).ravel()
        lines.append(f"const {key}: List<f64> = [{', '.join(number(v) for v in flat)}]\n")
    head, rest = text.split(start)
    with open(path, "w", encoding="utf-8") as f:
        f.write(head + start + "".join(lines) + end + rest.split(end)[1])


@topic
def linear():
    from sklearn import linear_model as lm
    x, y = line(40, 5, 1)
    xc, yc = data(45, 3, 2)
    two = yc < 2
    out = {"X": x, "Y": y, "XC": xc, "YC": yc, "XT": xc[two], "YT": yc[two]}

    def fitted(m):
        m.fit(x, y)
        return np.append(m.coef_, m.intercept_)

    out["LASSO"] = fitted(lm.Lasso(alpha=0.2, tol=1e-12, max_iter=100000))
    out["ELASTIC"] = fitted(lm.ElasticNet(alpha=0.3, l1_ratio=0.4, tol=1e-12, max_iter=100000))
    out["BARE"] = fitted(lm.Lasso(alpha=0.2, fit_intercept=False, tol=1e-12, max_iter=100000))
    m = lm.LassoCV(tol=1e-10, max_iter=100000, alphas=100)
    out["LASSO_CV"] = np.append(fitted(m), m.alpha_)
    m = lm.ElasticNetCV(l1_ratio=0.5, alphas=[0.01, 0.1, 1.0], tol=1e-10, max_iter=100000)
    out["ELASTIC_CV"] = np.append(fitted(m), m.alpha_)
    m = lm.RidgeCV()
    out["RIDGE_CV"] = np.append(fitted(m), m.alpha_)
    # The third column is the sum of the first two.
    same = np.column_stack([x[:, 0], x[:, 1], x[:, 0] + x[:, 1]])
    m = lm.LinearRegression().fit(same, y)
    out["DEPENDENT"] = np.append(m.coef_, m.intercept_)
    m = lm.RidgeClassifier(alpha=0.7).fit(xc, yc)
    out["RIDGE_CLASSES"] = np.append(m.coef_.ravel(), m.intercept_)
    out["RIDGE_CLASSES_PREDICTED"] = m.predict(xc)
    out["RIDGE_TWO"] = lm.RidgeClassifier().fit(xc[two], yc[two]).decision_function(xc[two])
    return out


@topic
def svm():
    from sklearn import svm as s
    x, y = data(45, 3, 3, spread=1.3)
    two = y < 2
    xr, yr = line(40, 4, 4)
    out = {"X": x, "Y": y, "XT": x[two], "YT": y[two], "XR": xr, "YR": yr}
    m = s.SVC(tol=1e-9).fit(x, y)
    out["RBF_SCORES"] = m.decision_function(x[:12])
    out["RBF_PREDICTED"] = m.predict(x)
    out["RBF_SUPPORT"] = m.support_
    m = s.SVC(kernel="linear", C=0.5, tol=1e-9).fit(x[two], y[two])
    out["LINEAR"] = np.append(m.coef_.ravel(), m.intercept_)
    out["LINEAR_SCORES"] = m.decision_function(x[two])
    m = s.SVC(kernel="linear", tol=1e-9).fit(x, y)
    out["LINEAR_THREE"] = np.append(m.coef_.ravel(), m.intercept_)
    m = s.SVC(kernel="poly", degree=2, coef0=1.0, gamma=0.3, tol=1e-9).fit(x, y)
    out["POLY_SCORES"] = m.decision_function(x[:8])
    m = s.SVC(kernel="sigmoid", gamma=0.05, tol=1e-9).fit(x[two], y[two])
    out["SIGMOID_SCORES"] = m.decision_function(x[two])
    rare = np.concatenate([np.where(y == 0)[0], np.where(y == 1)[0][:5]])
    m = s.SVC(class_weight="balanced", tol=1e-9).fit(x[rare], y[rare])
    out["RARE"] = rare
    out["RARE_SCORES"] = m.decision_function(x[rare])
    m = s.SVR(C=2.0, tol=1e-9).fit(xr, yr)
    out["SVR_FITTED"] = m.predict(xr)
    m = s.SVR(kernel="linear", epsilon=0.2, tol=1e-9).fit(xr, yr)
    out["SVR_LINEAR"] = m.predict(xr)
    m = s.OneClassSVM(nu=0.2, tol=1e-9).fit(x)
    out["ONE_CLASS"] = m.decision_function(x)
    m = s.LinearSVC(tol=1e-10, max_iter=1000000).fit(x, y)
    out["LINEAR_SVC"] = np.append(m.coef_.ravel(), m.intercept_)
    m = s.LinearSVC(loss="hinge", C=0.3, tol=1e-10, max_iter=1000000).fit(x[two], y[two])
    out["LINEAR_HINGE"] = np.append(m.coef_.ravel(), m.intercept_)
    m = s.LinearSVR(epsilon=0.1, tol=1e-10, max_iter=1000000).fit(xr, yr)
    out["LINEAR_SVR"] = np.append(m.coef_, m.intercept_)
    return out


@topic
def neighbors():
    from sklearn import neighbors as nb
    x, y = data(42, 3, 5, spread=1.4)
    q = np.round(np.random.RandomState(6).normal(size=(10, 3)) * 1.5, 3)
    t = np.round(x[:, 0] * 2 - x[:, 1], 3)
    out = {"X": x, "Y": y, "Q": q, "T": t}
    m = nb.NearestNeighbors(n_neighbors=4).fit(x)
    far, at = m.kneighbors(q)
    out["FAR"], out["AT"] = far, at
    for name, metric, p in (("MANHATTAN", "manhattan", 2), ("CHEBYSHEV", "chebyshev", 2), ("COSINE", "cosine", 2),
                            ("MINKOWSKI", "minkowski", 3)):
        out[name] = nb.NearestNeighbors(n_neighbors=3, metric=metric, p=p).fit(x).kneighbors(q)[0]
    far, at = nb.NearestNeighbors(radius=1.5).fit(x).radius_neighbors(q, sort_results=False)
    out["RADIUS_AT"] = np.concatenate([np.sort(a) for a in at])
    out["CLASS"] = nb.KNeighborsClassifier().fit(x, y).predict_proba(q)
    out["CLASS_BY_DISTANCE"] = nb.KNeighborsClassifier(7, weights="distance").fit(x, y).predict_proba(np.vstack([q, x[:3]]))
    out["VALUE"] = nb.KNeighborsRegressor(4).fit(x, t).predict(q)
    out["VALUE_BY_DISTANCE"] = nb.KNeighborsRegressor(4, weights="distance").fit(x, t).predict(q)
    out["RADIUS_CLASS"] = nb.RadiusNeighborsClassifier(4.0).fit(x, y).predict_proba(q)
    out["RADIUS_VALUE"] = nb.RadiusNeighborsRegressor(4.0, weights="distance").fit(x, t).predict(q)
    m = nb.NearestCentroid().fit(x, y)
    out["CENTROIDS"], out["CENTROID_CLASS"] = m.centroids_, m.predict(q)
    m = nb.LocalOutlierFactor(5)
    out["OUTLIERS"] = m.fit_predict(x)
    out["FACTORS"] = m.negative_outlier_factor_
    m = nb.LocalOutlierFactor(5, contamination=0.1)
    out["OUTLIERS_SHARE"] = m.fit_predict(x)
    out["DENSITY"] = nb.KernelDensity(bandwidth=0.7).fit(x).score_samples(q)
    return out


@topic
def bayes():
    from sklearn import naive_bayes as nb
    x, y = data(36, 3, 7)
    r = np.random.RandomState(8)
    counts = r.poisson(1.5 + 2.0 * np.array([[1, 0, 0, 1], [0, 1, 0, 1], [0, 0, 1, 0]])[y.astype(int)]).astype(float)
    kinds = r.randint(0, 3, size=(36, 2)).astype(float)
    out = {"X": x, "Y": y, "COUNTS": counts, "KINDS": kinds}
    m = nb.GaussianNB().fit(x, y)
    out["GAUSS"], out["GAUSS_VARIANCE"] = m.predict_proba(x), m.var_
    m = nb.MultinomialNB(alpha=0.5).fit(counts, y)
    out["MULTI"], out["MULTI_LOGS"] = m.predict_proba(counts), m.feature_log_prob_
    out["COMPLEMENT"] = nb.ComplementNB().fit(counts, y).predict_proba(counts)
    out["COMPLEMENT_NORM"] = nb.ComplementNB(norm=True).fit(counts, y).predict_proba(counts)
    out["BERNOULLI"] = nb.BernoulliNB(binarize=1.0, fit_prior=False).fit(counts, y).predict_proba(counts)
    out["CATEGORIES"] = nb.CategoricalNB().fit(kinds, y).predict_proba(kinds)
    return out


if __name__ == "__main__":
    import sklearn
    if not sklearn.__version__.startswith("1.10"):
        sys.exit(f"scikit-learn 1.10 is needed, not {sklearn.__version__}")
    for name in sys.argv[1:] or TOPICS:
        write(name, TOPICS[name]())
        print(name)
