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


@topic
def metrics():
    from sklearn import metrics as m
    r = np.random.RandomState(9)
    t = r.randint(0, 3, 50)
    p = np.where(r.uniform(size=50) < 0.7, t, r.randint(0, 3, 50))
    b, c = (t > 0).astype(int), (p > 0).astype(int)
    s = np.round(0.6 * b + 0.7 * r.uniform(size=50), 1)
    probabilities = r.dirichlet([1, 1, 1], size=50) + 1.2 * np.eye(3)[t]
    probabilities = np.round(probabilities / probabilities.sum(axis=1, keepdims=True), 4)
    probabilities /= probabilities.sum(axis=1, keepdims=True)
    yt = np.round(np.abs(r.normal(size=30)) * 5 + 0.1, 3)
    yp = np.round(np.abs(yt + r.normal(size=30)) + 0.05, 3)
    relevance = r.randint(0, 4, size=(4, 6))
    order = np.round(r.normal(size=(4, 6)), 1)
    out = {"T": t, "P": p, "B": b, "C": c, "S": s, "CHANCES": probabilities, "YT": yt, "YP": yp, "RELEVANCE": relevance,
           "ORDER": order}
    out["CLASSES"] = [m.balanced_accuracy_score(t, p), m.balanced_accuracy_score(t, p, adjusted=True),
                      m.matthews_corrcoef(t, p), m.cohen_kappa_score(t, p), m.cohen_kappa_score(t, p, weights="linear"),
                      m.cohen_kappa_score(t, p, weights="quadratic"), m.zero_one_loss(t, p), m.hamming_loss(t, p),
                      m.fbeta_score(t, p, beta=2, average="macro"), m.fbeta_score(t, p, beta=0.5, average="weighted"),
                      m.fbeta_score(b, c, beta=2), m.jaccard_score(t, p, average="macro"),
                      m.jaccard_score(t, p, average="weighted"), m.jaccard_score(b, c), m.precision_score(b, c),
                      m.recall_score(b, c), m.f1_score(t, p, average="micro")]
    out["EACH"] = np.array(m.precision_recall_fscore_support(t, p))
    x, y, cuts = m.roc_curve(b, s)
    out["ROC_X"], out["ROC_Y"], out["ROC_CUTS"] = x, y, cuts[1:]
    y, x, cuts = m.precision_recall_curve(b, s)
    out["PR_X"], out["PR_Y"], out["PR_CUTS"] = x, y, cuts
    out["SCORES"] = [m.average_precision_score(b, s), m.auc(*m.roc_curve(b, s)[:2]), m.brier_score_loss(b, np.clip(s, 0, 1)),
                     m.hinge_loss(b, s * 2 - 1), m.top_k_accuracy_score(t, probabilities, k=2),
                     m.roc_auc_score(t, probabilities, multi_class="ovr"),
                     m.roc_auc_score(t, probabilities, multi_class="ovr", average="weighted"),
                     m.roc_auc_score(t, probabilities, multi_class="ovo"),
                     m.roc_auc_score(t, probabilities, multi_class="ovo", average="weighted"),
                     m.ndcg_score(relevance, order), m.ndcg_score(relevance, order, k=3), m.dcg_score(relevance, order)]
    out["NUMBERS"] = [m.root_mean_squared_error(yt, yp), m.mean_absolute_percentage_error(yt, yp),
                      m.median_absolute_error(yt, yp), m.max_error(yt, yp), m.explained_variance_score(yt, yp),
                      m.mean_squared_log_error(yt, yp), m.root_mean_squared_log_error(yt, yp),
                      m.mean_pinball_loss(yt, yp, alpha=0.3), m.mean_poisson_deviance(yt, yp), m.mean_gamma_deviance(yt, yp)]
    print(m.classification_report(t, p))
    x, y = data(40, 3, 10)
    q = x[:5] + 0.5
    g = np.where(r.uniform(size=40) < 0.8, y, r.randint(0, 4, 40)).astype(int)
    out.update({"X": x, "Y": y, "G": g, "Q": q})
    out["GROUPS"] = [m.silhouette_score(x, g), m.silhouette_score(x, g, metric="manhattan"), m.calinski_harabasz_score(x, g),
                     m.davies_bouldin_score(x, g), m.mutual_info_score(y, g), m.normalized_mutual_info_score(y, g),
                     m.adjusted_mutual_info_score(y, g), *m.homogeneity_completeness_v_measure(y, g), m.rand_score(y, g),
                     m.fowlkes_mallows_score(y, g), m.adjusted_rand_score(y, g)]
    out["SILHOUETTES"] = m.silhouette_samples(x, g)
    w = m.pairwise
    out["PAIRS"] = np.concatenate([f.ravel() for f in (
        w.euclidean_distances(q, x[:4]), w.manhattan_distances(q, x[:4]), w.cosine_distances(q, x[:4]),
        w.cosine_similarity(q, x[:4]), w.linear_kernel(q, x[:4]), w.rbf_kernel(q, x[:4]),
        w.rbf_kernel(q, x[:4], gamma=0.3), w.polynomial_kernel(q, x[:4]),
        w.sigmoid_kernel(q, x[:4]), w.laplacian_kernel(q, x[:4]))])
    return out


@topic
def select():
    from sklearn import model_selection as ms, svm, linear_model as lm, naive_bayes as nb
    x, y = data(47, 3, 11, spread=0.9)
    y = np.array([0, 1, 1, 2, 1, 0, 2, 2, 1, 0] * 5)[:47].astype(float)
    x = np.round(x + y[:, None], 3)
    g = np.array([3, 1, 4, 1, 5, 2, 6, 5, 3, 5] * 5)[:47]
    out = {"X": x, "Y": y, "G": g}

    def tests(s, *more):
        # Which fold tests each sample, one list per split.
        return np.concatenate([np.append(test, -1) for _, test in s.split(x, y, *more)])

    out["STRATIFIED"] = tests(ms.StratifiedKFold(4))
    out["GROUPED"] = tests(ms.GroupKFold(3), g)
    out["ONE_GROUP"] = tests(ms.LeaveOneGroupOut(), g)
    out["IN_TIME"] = tests(ms.TimeSeriesSplit(4, gap=1))
    out["IN_TIME_TRAIN"] = [len(train) for train, _ in ms.TimeSeriesSplit(4, gap=1).split(x)]
    out["ALONE"] = ms.cross_val_score(nb.GaussianNB(), x, y, cv=ms.LeaveOneOut())
    folds = ms.StratifiedKFold(5)
    out["SCORES"] = ms.cross_val_score(nb.GaussianNB(), x, y, cv=folds)
    out["SCORES_F1"] = ms.cross_val_score(nb.GaussianNB(), x, y, cv=folds, scoring="f1_macro")
    out["SCORES_LOSS"] = ms.cross_val_score(nb.GaussianNB(), x, y, cv=folds, scoring="neg_log_loss")
    out["SCORES_AUC"] = ms.cross_val_score(lm.RidgeClassifier(), x, y == 2, cv=folds, scoring="roc_auc")
    out["HELD_OUT"] = ms.cross_val_predict(nb.GaussianNB(), x, y, cv=folds)
    out["HELD_OUT_CHANCES"] = ms.cross_val_predict(nb.GaussianNB(), x, y, cv=folds, method="predict_proba")
    s = ms.GridSearchCV(svm.SVC(tol=1e-6), {"C": [0.1, 1.0, 10.0], "gamma": [0.01, 0.1]}).fit(x, y)
    out["GRID"] = s.cv_results_["mean_test_score"]
    out["GRID_DEVIATION"] = s.cv_results_["std_test_score"]
    out["GRID_RANK"] = s.cv_results_["rank_test_score"]
    out["BEST"] = [s.best_params_["C"], s.best_params_["gamma"], s.best_score_, s.best_index_]
    out["BEST_PREDICTED"] = s.predict(x)
    sizes, train, test = ms.learning_curve(nb.GaussianNB(), x, y, cv=folds, train_sizes=[0.5, 1.0])
    out["CURVE_SIZES"], out["CURVE_TRAIN"], out["CURVE_TEST"] = sizes, train, test
    return out


@topic
def ensembles():
    from sklearn import ensemble as e, tree, linear_model as lm, naive_bayes as nb, multiclass as mc, svm, neighbors as ng
    x, y = data(60, 4, 12, spread=1.4)
    two = y < 2
    xr, yr = line(60, 4, 13)
    out = {"X": x, "Y": y, "XT": x[two], "YT": y[two], "XR": xr, "YR": yr}
    m = tree.DecisionTreeClassifier(max_depth=3, random_state=0).fit(x, y)
    out["TREE_GAINS"] = m.feature_importances_
    m = tree.DecisionTreeClassifier(max_depth=3, criterion="entropy", random_state=0).fit(x, y)
    out["ENTROPY"], out["ENTROPY_GAINS"] = m.predict_proba(x), m.feature_importances_
    rare = np.concatenate([np.where(y == 0)[0], np.where(y == 1)[0][:6]])
    m = tree.DecisionTreeClassifier(max_depth=2, class_weight="balanced", random_state=0).fit(x[rare], y[rare])
    out["RARE"], out["RARE_TREE"] = rare, m.predict_proba(x[rare])
    m = tree.DecisionTreeRegressor(max_depth=3, random_state=0).fit(xr, yr)
    out["REGRESSION_GAINS"] = m.feature_importances_
    m = e.GradientBoostingRegressor(n_estimators=30, max_depth=2, random_state=0).fit(xr, yr)
    out["BOOST_R"] = m.predict(xr)
    # Larger leaves, so that no two features cut a node the same way.
    m = e.GradientBoostingRegressor(n_estimators=30, max_depth=2, min_samples_leaf=8, random_state=0).fit(xr, yr)
    out["BOOST_R_GAINS"] = m.feature_importances_
    m = e.GradientBoostingRegressor(n_estimators=30, max_depth=2, loss="huber", alpha=0.7, random_state=0).fit(xr[:, :1], yr)
    out["BOOST_HUBER"] = m.predict(xr[:, :1])
    # One feature: the signs of errors tie splits of different features,
    # and scikit-learn then picks one at random.
    m = e.GradientBoostingRegressor(n_estimators=30, max_depth=2, loss="absolute_error", random_state=0).fit(xr[:, :1], yr)
    out["BOOST_ABSOLUTE"] = m.predict(xr[:, :1])
    m = e.GradientBoostingRegressor(n_estimators=30, max_depth=2, loss="quantile", alpha=0.8, random_state=0).fit(xr[:, :1], yr)
    out["BOOST_QUANTILE"] = m.predict(xr[:, :1])
    m = e.GradientBoostingClassifier(n_estimators=20, max_depth=2, random_state=0).fit(x, y)
    out["BOOST_C"] = m.predict_proba(x)
    m = e.GradientBoostingClassifier(n_estimators=20, max_depth=2, learning_rate=0.3, random_state=0).fit(x[two], y[two])
    out["BOOST_TWO"] = m.decision_function(x[two])
    m = e.HistGradientBoostingRegressor(max_iter=25, min_samples_leaf=5, max_leaf_nodes=6).fit(xr, yr)
    out["HIST_R"] = m.predict(xr)
    holes = xr.copy()
    holes[::7, 0] = np.nan
    holes[3::11, 2] = np.nan
    m = e.HistGradientBoostingRegressor(max_iter=25, min_samples_leaf=5, l2_regularization=0.5).fit(holes, yr)
    out["HOLES"], out["HIST_HOLES"] = holes, m.predict(holes)
    m = e.HistGradientBoostingClassifier(max_iter=15, min_samples_leaf=8, max_depth=3).fit(x, y)
    out["HIST_C"] = m.predict_proba(x)
    m = e.HistGradientBoostingClassifier(max_iter=15, min_samples_leaf=5).fit(x[two], y[two])
    out["HIST_TWO"] = m.decision_function(x[two])
    # Too many numbers to write down: both sides compute them.
    i = np.arange(700)
    wide = np.stack([(i * 7919 % 701) / 701.0, (i * 104729 % 1009) / 1009.0], axis=1)
    yw = wide[:, 0] * wide[:, 0] + wide[:, 1]
    m = e.HistGradientBoostingRegressor(max_iter=10).fit(wide, yw)
    out["BINNED"] = m.predict(wide[:10])
    m = e.AdaBoostClassifier(n_estimators=12, random_state=0).fit(x, y)
    out["ADA"], out["ADA_WEIGHTS"], out["ADA_CHANCES"] = m.decision_function(x), m.estimator_weights_, m.predict_proba(x)
    m = e.AdaBoostClassifier(n_estimators=12, random_state=0).fit(x[two], y[two])
    out["ADA_TWO"], out["ADA_TWO_CHANCES"] = m.decision_function(x[two]), m.predict_proba(x[two])
    parts = [("a", nb.GaussianNB()), ("b", ng.KNeighborsClassifier(3)), ("c", svm.SVC())]
    out["HARD"] = e.VotingClassifier(parts).fit(x, y).predict(x)
    m = e.VotingClassifier(parts[:2], voting="soft", weights=[2, 1]).fit(x, y)
    out["SOFT"] = m.predict_proba(x)
    numbers = [("a", lm.Ridge()), ("b", ng.KNeighborsRegressor(3))]
    out["MEAN"] = e.VotingRegressor(numbers).fit(xr, yr).predict(xr)
    m = e.StackingClassifier(parts, final_estimator=nb.GaussianNB()).fit(x, y)
    out["STACK"] = m.predict_proba(x)
    m = e.StackingClassifier(parts[:2], final_estimator=nb.GaussianNB(), passthrough=True).fit(x[two], y[two])
    out["STACK_TWO"] = m.predict_proba(x[two])
    out["STACK_R"] = e.StackingRegressor(numbers, final_estimator=lm.RidgeCV()).fit(xr, yr).predict(xr)
    m = mc.OneVsRestClassifier(svm.SVC(tol=1e-8)).fit(x, y)
    out["REST"], out["REST_SAID"] = m.decision_function(x), m.predict(x)
    m = mc.OneVsOneClassifier(nb.GaussianNB()).fit(x, y)
    out["ONE"], out["ONE_SAID"] = m.decision_function(x), m.predict(x)
    return out


@topic
def decompose():
    from sklearn import decomposition as d
    x, _ = data(25, 4, 21)
    wide, _ = data(6, 9, 22)
    out = {"X": x, "WIDE": wide}
    m = d.PCA(3).fit(x)
    out["PCA_"], out["PCA_AXES"], out["PCA_RATIO"] = m.transform(x), m.components_, m.explained_variance_ratio_
    out["PCA_VARIANCE"], out["PCA_VALUES"], out["PCA_NOISE"] = m.explained_variance_, m.singular_values_, [m.noise_variance_]
    out["PCA_BACK"] = m.inverse_transform(m.transform(x))
    m = d.PCA(0.9, whiten=True).fit(x)
    out["PCA_WHITE"], out["PCA_WHITE_BACK"] = m.transform(x), m.inverse_transform(m.transform(x))
    m = d.PCA(3).fit(wide)
    out["PCA_WIDE"] = m.transform(wide)
    m = d.TruncatedSVD(2, algorithm="arpack").fit(x)
    out["SVD"], out["SVD_RATIO"] = m.transform(x), m.explained_variance_ratio_
    plus = np.abs(x)
    m = d.NMF(2, tol=1e-9, max_iter=5000)
    w = m.fit_transform(plus)
    out["NMF_"], out["NMF_PARTS"], out["NMF_ERROR"] = w, m.components_, [m.reconstruction_err_]
    out["NMF_NEW"] = m.transform(plus[:5] * 0.5)
    m = d.NMF(2, tol=1e-9, max_iter=5000, alpha_W=0.01, l1_ratio=0.3)
    out["NMF_SMALL"] = m.fit_transform(plus)
    m = d.KernelPCA(3, kernel="rbf", gamma=0.1).fit(x[:20])
    out["KERNEL"], out["KERNEL_NEW"] = m.transform(x[:20]), m.transform(x[20:])
    m = d.KernelPCA(2, kernel="poly", degree=2).fit(x[:20])
    out["KERNEL_POLY"] = m.transform(x[:20])
    m = d.FastICA(2, w_init=np.eye(2), whiten_solver="svd", tol=1e-10, max_iter=1000).fit(x)
    out["ICA"], out["ICA_MIXING"] = m.transform(x), m.mixing_
    return out


@topic
def cluster():
    from sklearn import cluster as c, mixture as mx
    x, _ = data(45, 2, 31, spread=1.0)
    out = {"X": x}
    m = c.DBSCAN(eps=0.9, min_samples=4).fit(x)
    out["DBSCAN_"], out["DBSCAN_CORE"] = m.labels_, m.core_sample_indices_
    for name in ["ward", "complete", "average", "single"]:
        m = c.AgglomerativeClustering(4, linkage=name, compute_distances=True).fit(x)
        out[name.upper()], out[name.upper() + "_FAR"] = m.labels_, m.distances_
    out["CUT"] = c.AgglomerativeClustering(None, linkage="average", metric="manhattan", distance_threshold=2.5).fit_predict(x)
    m = c.MeanShift(bandwidth=1.6).fit(x)
    out["SHIFT"], out["SHIFT_CENTRES"], out["BANDWIDTH"] = m.labels_, m.cluster_centers_, [c.estimate_bandwidth(x)]
    m = c.HDBSCAN(min_cluster_size=5, copy=True).fit(x)
    out["HDBSCAN_"], out["HDBSCAN_FIRM"] = m.labels_, m.probabilities_
    out["HDBSCAN_LEAF"] = c.HDBSCAN(min_cluster_size=4, min_samples=2, cluster_selection_method="leaf", copy=True).fit_predict(x)
    out["HDBSCAN_ONE"] = c.HDBSCAN(min_cluster_size=20, allow_single_cluster=True, copy=True).fit_predict(x)
    m = c.OPTICS(min_samples=4, xi=0.1).fit(x)
    out["OPTICS_"], out["OPTICS_ORDER"] = m.labels_, m.ordering_
    out["OPTICS_REACH"] = m.reachability_[m.ordering_][1:]
    out["OPTICS_AT"] = c.cluster_optics_dbscan(reachability=m.reachability_, core_distances=m.core_distances_, ordering=m.ordering_, eps=0.8)
    out["SPECTRAL"] = c.SpectralClustering(3, random_state=0).fit_predict(x)
    out["SPECTRAL_NEAR"] = c.SpectralClustering(3, affinity="nearest_neighbors", random_state=0).fit_predict(x)
    m = c.AffinityPropagation(random_state=0, preference=-30).fit(x)
    out["AFFINITY"], out["AFFINITY_CENTRES"] = m.labels_, m.cluster_centers_indices_
    out["KMEANS"] = [c.KMeans(3, n_init=20, random_state=0).fit(x).inertia_]
    for name in ["full", "tied", "diag", "spherical"]:
        m = mx.GaussianMixture(3, covariance_type=name, tol=1e-12, max_iter=5000, random_state=0, n_init=5).fit(x)
        out["MIX_" + name.upper()] = m.score_samples(x)
        out["MIX_" + name.upper() + "_BIC"] = [m.bic(x), m.aic(x)]
    return out


@topic
def preprocess():
    from sklearn import preprocessing as p, impute as im, compose, feature_selection as f, linear_model as lm, tree
    x, y = data(24, 3, 41)
    new, _ = data(5, 3, 42)
    out = {"X": x, "Y": y, "NEW": new}
    def both(name, m, back=True):
        m.fit(x)
        out[name] = np.concatenate([np.ravel(m.transform(x)), np.ravel(m.transform(new))])
        if back:
            out[name + "_BACK"] = m.inverse_transform(m.transform(x))
    both("MIN_MAX", p.MinMaxScaler((-1, 2)))
    both("MAX_ABS", p.MaxAbsScaler())
    both("ROBUST", p.RobustScaler())
    both("ROBUST_WIDE", p.RobustScaler(with_centering=False, quantile_range=(10.0, 80.0)))
    for name in ["l1", "l2", "max"]:
        both("NORM_" + name.upper(), p.Normalizer(norm=name), back=False)
    both("POLY", p.PolynomialFeatures(3), back=False)
    both("CROSS", p.PolynomialFeatures(2, interaction_only=True, include_bias=False), back=False)
    for name in ["uniform", "quantile", "kmeans"]:
        both("BINS_" + name.upper(), p.KBinsDiscretizer(4, encode="ordinal", strategy=name), back=False)
    both("BINS_HOT", p.KBinsDiscretizer(3, encode="onehot-dense"), back=False)
    # 9 quantiles, so that their ranks are exact in floating point.
    both("QUANTILE", p.QuantileTransformer(n_quantiles=9))
    both("QUANTILE_NORMAL", p.QuantileTransformer(n_quantiles=24, output_distribution="normal"))
    both("POWER", p.PowerTransformer())
    out["POWER_LAMBDAS"] = p.PowerTransformer().fit(x).lambdas_
    plus = np.abs(x) + 0.5
    m = p.PowerTransformer("box-cox", standardize=False).fit(plus)
    out["BOX_COX"], out["BOX_COX_LAMBDAS"] = m.transform(plus), m.lambdas_
    holes = x.copy()
    holes[::5, 0] = np.nan
    holes[2::6, 2] = np.nan
    holes[10, 1] = np.nan
    out["HOLES"] = holes
    out["FILL_MEAN"] = im.SimpleImputer(add_indicator=True).fit_transform(holes)
    out["FILL_MEDIAN"] = im.SimpleImputer(strategy="median").fit_transform(holes)
    out["FILL_NEAR"] = im.KNNImputer(n_neighbors=3).fit_transform(holes)
    out["FILL_NEAR_WEIGHTED"] = im.KNNImputer(n_neighbors=4, weights="distance").fit_transform(holes)
    c = compose.ColumnTransformer([("a", p.StandardScaler(), [0, 2]), ("b", p.KBinsDiscretizer(3, encode="ordinal"), [1])], remainder="passthrough")
    out["COLUMNS"] = c.fit_transform(np.hstack([x, x[:, :1]]))
    s = f.f_classif(x, y)
    out["F_CLASS"], out["F_CLASS_P"] = s
    out["CHI2"], out["CHI2_P"] = f.chi2(plus, y)
    t = x[:, 0] * 2 + x[:, 1]
    t = np.round(t + np.round(np.random.RandomState(5).normal(size=24), 6), 6)
    out["T"] = t
    out["F_LINE"], out["F_LINE_P"] = f.f_regression(x, t)
    out["INFO_CLASS"] = f.mutual_info_classif(x, y, random_state=0)
    # With 2 or 3 neighbours, scikit-learn counts one sample whose distance
    # is the limit itself, from rounding; with 5, none is that close.
    out["INFO_LINE"] = f.mutual_info_regression(x, t, n_neighbors=5, random_state=0)
    out["BEST"] = f.SelectKBest(f.f_regression, k=2).fit(x, t).get_support(True)
    out["PERCENT"] = f.SelectPercentile(f.f_classif, percentile=40).fit(x, y).get_support(True)
    r = f.RFE(lm.LinearRegression(), n_features_to_select=1).fit(x, t)
    out["RANKING"] = r.ranking_
    out["FROM_MODEL"] = f.SelectFromModel(lm.LinearRegression()).fit(x, t).get_support(True)
    return out


TEXTS = [
    "The cat sat on the mat, and the cat slept.", "Dogs chase cats; a dog barked at the cat!", "Stock prices fell as markets closed lower",
    "Markets rallied: stock traders cheered prices", "The dog and the cat are friends", "Élan vital: naïve traders sold stock_options in 2024",
    "My cat purrs while the dog sleeps on a mat", "Prices of stock rose, and markets closed higher",
]
ABOUT = [0, 0, 1, 1, 0, 1, 0, 1]


@topic
def text():
    from sklearn.feature_extraction import text as t
    from sklearn import naive_bayes as nb, linear_model as lm, svm, decomposition as d
    y = np.array(ABOUT)
    out = {"Y": y}
    def words(name, v):
        # The name of each column too, as the sum of its letters' codes.
        m = v.fit_transform(TEXTS).toarray()
        out[name] = m
        out[name + "_NAMES"] = [sum(ord(c) * (i + 1) for i, c in enumerate(w)) for w in v.get_feature_names_out()]
    words("COUNTS", t.CountVectorizer())
    words("PAIRS", t.CountVectorizer(ngram_range=(1, 2), min_df=2, stop_words="english"))
    words("LETTERS", t.CountVectorizer(analyzer="char", ngram_range=(2, 3), max_features=12))
    words("IN_WORDS", t.CountVectorizer(analyzer="char_wb", ngram_range=(3, 5), min_df=4, max_df=0.9, binary=True))
    words("TFIDF", t.TfidfVectorizer())
    words("TFIDF_OTHER", t.TfidfVectorizer(norm="l1", smooth_idf=False, sublinear_tf=True, min_df=2))
    h = t.HashingVectorizer(n_features=32).transform(TEXTS).toarray()
    out["HASHED"] = h
    v = t.TfidfVectorizer()
    x = v.fit_transform(TEXTS)
    out["BAYES"] = nb.MultinomialNB().fit(x, y).predict_proba(x)
    out["COMPLEMENT"] = nb.ComplementNB().fit(x, y).predict_proba(x)
    out["BERNOULLI"] = nb.BernoulliNB().fit(x, y).predict_proba(x)
    m = lm.LogisticRegression(tol=1e-10, max_iter=10000).fit(x, y)
    out["LOGISTIC"] = m.predict_proba(x)
    three = np.array([0, 0, 1, 1, 0, 2, 0, 2])
    out["THREE"] = three
    out["LOGISTIC_THREE"] = lm.LogisticRegression(tol=1e-10, max_iter=10000, class_weight="balanced").fit(x, three).predict_proba(x)
    out["MARGIN"] = svm.LinearSVC(tol=1e-10, max_iter=1000000).fit(x, y).decision_function(x)
    m = d.TruncatedSVD(3, algorithm="arpack").fit(x)
    out["MEANING"], out["MEANING_RATIO"] = m.transform(x), m.explained_variance_ratio_
    a, ya = data(50, 5, 61, spread=1.5)
    two = ya < 2
    out["A"], out["YA"], out["AT"], out["YT"] = a, ya, a[two], ya[two]
    m = lm.LogisticRegression(C=0.3, l1_ratio=1.0, solver="saga", tol=1e-12, max_iter=200000).fit(a[two], ya[two])
    out["L1"], out["L1_START"] = m.coef_, m.intercept_
    m = lm.LogisticRegression(C=0.3, l1_ratio=0.5, solver="saga", tol=1e-12, max_iter=200000).fit(a, ya)
    out["ELASTIC"] = m.predict_proba(a)
    return out


@topic
def general():
    from sklearn import linear_model as lm, discriminant_analysis as da, kernel_ridge, isotonic, calibration, naive_bayes, svm
    from scipy import sparse
    x, y = line(40, 4, 71)
    xc, yc = data(45, 3, 72, spread=1.5)
    two = yc < 2
    out = {"X": x, "Y": y, "XC": xc, "YC": yc, "XT": xc[two], "YT": yc[two]}
    both = lambda m: np.append(m.coef_, m.intercept_)
    kw = dict(shuffle=False, max_iter=30, tol=1e-3)
    for loss in ("hinge", "squared_hinge", "log_loss", "modified_huber"):
        # The squared losses take steps too large for the default rate here.
        small = dict(learning_rate="constant", eta0=0.01) if loss in ("squared_hinge", "modified_huber") else {}
        out["SGD_" + loss.upper()] = both(lm.SGDClassifier(loss=loss, alpha=0.01, **kw, **small).fit(xc, yc))
    m = lm.SGDClassifier(loss="modified_huber", alpha=0.01, class_weight="balanced", learning_rate="constant", eta0=0.01, **kw).fit(xc[:40], yc[:40])
    out["SGD_CHANCES"] = m.predict_proba(xc)
    out["SGD_ELASTIC"] = both(lm.SGDClassifier(alpha=0.02, penalty="elasticnet", l1_ratio=0.4, **kw).fit(xc[two], yc[two]))
    out["SGD_AVERAGE"] = both(lm.SGDClassifier(alpha=0.02, average=True, **kw).fit(xc[two], yc[two]))
    out["SGD_SPARSE"] = both(lm.SGDClassifier(alpha=0.02, **kw).fit(sparse.csr_matrix(xc), yc))
    out["SGD_ADAPTIVE"] = both(lm.SGDClassifier(alpha=0.02, learning_rate="adaptive", eta0=0.1, shuffle=False, max_iter=400).fit(xc[two], yc[two]))
    out["PERCEPTRON"] = both(lm.Perceptron(**kw).fit(xc, yc))
    out["SGD_SQUARED"] = both(lm.SGDRegressor(**kw).fit(x, y))
    out["SGD_HUBER"] = both(lm.SGDRegressor(loss="huber", epsilon=0.5, **kw).fit(x, y))
    out["SGD_EPSILON"] = both(lm.SGDRegressor(loss="epsilon_insensitive", epsilon=0.2, learning_rate="constant", eta0=0.02, penalty="l1", alpha=0.01, **kw).fit(x, y))
    wild = y.copy()
    wild[::9] += 40
    out["WILD"] = wild
    m = lm.HuberRegressor(tol=1e-9, max_iter=10000).fit(x, wild)
    out["HUBER"] = np.append(both(m), m.scale_)
    counts = np.round(np.exp(0.2 * y + 0.5))
    amounts = np.round(np.exp(0.15 * y) + 0.05, 3)
    out["N_EVENTS"], out["AMOUNTS"] = counts, amounts
    for name, m, t in (
        ("POISSON", lm.PoissonRegressor(alpha=0.1, tol=1e-9, max_iter=5000), counts),
        ("GAMMA", lm.GammaRegressor(alpha=0.1, tol=1e-9, max_iter=5000), amounts),
        ("TWEEDIE", lm.TweedieRegressor(power=1.5, alpha=0.1, tol=1e-9, max_iter=5000), counts),
        ("TWEEDIE_0", lm.TweedieRegressor(power=0, alpha=0.1, tol=1e-9, max_iter=5000), y),
    ):
        m.fit(x, t)
        out[name] = np.append(both(m), m.score(x, t))
    m = lm.BayesianRidge().fit(x, y)
    out["BAYESIAN"] = np.append(both(m), [m.alpha_, m.lambda_])
    out["BAYESIAN_STD"] = m.predict(x[:8], return_std=True)[1]
    out["KERNEL_RIDGE"] = kernel_ridge.KernelRidge(alpha=0.5, kernel="rbf", gamma=0.3).fit(x, y).predict(x[::3] + 0.1)
    r = np.random.RandomState(73)
    a = np.round(r.uniform(0, 5, 30), 1)
    b = np.round(a + r.normal(size=30), 3)
    at = np.linspace(-0.5, 5.5, 23)
    out["ISO_X"], out["ISO_Y"], out["ISO_AT"] = a, b, at
    out["ISOTONIC"] = isotonic.IsotonicRegression().fit(a, b).predict(at)
    out["ISOTONIC_DOWN"] = isotonic.IsotonicRegression(increasing=False, out_of_bounds="clip", y_min=-4).fit(a, -b).predict(at)
    m = da.LinearDiscriminantAnalysis().fit(xc, yc)
    out["LDA"], out["LDA_MAP"], out["LDA_RATIO"] = m.predict_proba(xc), np.abs(m.transform(xc)), m.explained_variance_ratio_
    m = da.LinearDiscriminantAnalysis(priors=[0.7, 0.3]).fit(xc[two], yc[two])
    out["LDA_TWO"], out["LDA_TWO_COEF"] = m.predict_proba(xc), both(m)
    out["QDA"] = da.QuadraticDiscriminantAnalysis().fit(xc, yc).predict_proba(xc)
    out["QDA_TWO"] = da.QuadraticDiscriminantAnalysis(reg_param=0.2).fit(xc[two], yc[two]).decision_function(xc)
    big, yb = data(90, 3, 74, spread=2.0)
    out["XB"], out["YB"] = big, yb
    out["CALIBRATED"] = calibration.CalibratedClassifierCV(naive_bayes.GaussianNB(), cv=3).fit(big, yb).predict_proba(big)
    out["CALIBRATED_ISO"] = calibration.CalibratedClassifierCV(naive_bayes.GaussianNB(), cv=3, method="isotonic").fit(big, yb).predict_proba(big)
    t = yb > 0
    out["CALIBRATED_MARGIN"] = calibration.CalibratedClassifierCV(svm.LinearSVC(tol=1e-10, max_iter=10 ** 6), cv=3).fit(big, t).predict_proba(big)
    p = naive_bayes.GaussianNB().fit(big, t).predict_proba(big)[:, 1]
    out["CHANCE"] = p
    p = np.array([float(f"{v:.10g}") for v in p])
    out["CURVE"] = np.concatenate(calibration.calibration_curve(t, p, n_bins=5, strategy="uniform"))
    out["CURVE_EVEN"] = np.concatenate(calibration.calibration_curve(t, p, n_bins=4, strategy="quantile"))
    return out


@topic
def network():
    from sklearn import neural_network as nn, manifold
    from sklearn.datasets import load_iris
    x, y = data(40, 4, 81, spread=1.5)
    two = (y > 0).astype(float)
    t = np.round(x[:, 0] - 0.5 * x[:, 1] * x[:, 2], 3)
    out = {"X": x, "Y": y, "T": t}
    flat = lambda m: np.concatenate([np.concatenate([c.ravel(), b]) for c, b in zip(m.coefs_, m.intercepts_)])

    # One pass from scikit-learn's own start, then six more from there.
    def steps(name, m, target):
        m.set_params(warm_start=True, shuffle=False, max_iter=1, random_state=0)
        m.fit(x, target)
        out[name + "_FROM"] = flat(m)
        m.set_params(max_iter=6)
        m.fit(x, target)
        out[name + "_TO"] = flat(m)
        out[name + "_LOSS"] = m.loss_curve_[-6:]
        out[name + "_SAID"] = m.predict_proba(x) if hasattr(m, "predict_proba") else m.predict(x)
    steps("ADAM", nn.MLPClassifier((5, 3), batch_size=16, learning_rate_init=0.02), y)
    steps("MOMENTUM", nn.MLPClassifier((4,), activation="tanh", solver="sgd", batch_size=15, learning_rate_init=0.05, alpha=0.01), two)
    steps("REGRESSION", nn.MLPRegressor(hidden_layer_sizes=(4,), activation="logistic", learning_rate_init=0.05, alpha=0.1), t)
    out["ISOMAP"] = manifold.Isomap(n_neighbors=8).fit_transform(x)
    out["SPECTRAL"] = manifold.SpectralEmbedding(affinity="rbf", gamma=0.2, eigen_solver="arpack", random_state=0).fit_transform(x)
    iris = load_iris()
    some = iris.data[::3] + np.arange(50)[:, None] * 1e-4
    m = manifold.TSNE(method="exact", perplexity=10, init="pca")
    e = m.fit_transform(some)
    out["TSNE_KL"] = [m.kl_divergence_]
    out["TRUST"] = [manifold.trustworthiness(x, x[:, :2], n_neighbors=5)]
    out["IRIS_SUMS"] = np.append(iris.data.sum(axis=0), [(iris.data[:, j] * iris.target).sum() for j in range(4)])
    return out


@topic
def facade():
    """The same calls as learn_facade.dovy, which writes them as scikit-learn does."""
    from sklearn import svm, linear_model as lm, model_selection as ms, metrics as m, ensemble as e, preprocessing as p
    from sklearn import neighbors, pipeline, impute, compose, decomposition
    x, y = data(60, 3, 91, spread=1.5)
    out = {"X": x, "Y": y}
    out["SCORES"] = ms.cross_val_score(svm.SVC(C=2.0, kernel="poly", degree=2, tol=1e-8), x, y, cv=4)
    out["MACRO"] = ms.cross_val_score(neighbors.KNeighborsClassifier(3, weights="distance", metric="manhattan"), x, y, scoring="f1_macro", cv=3)
    g = ms.GridSearchCV(svm.SVC(tol=1e-8), {"C": [0.1, 1.0, 10.0], "gamma": [0.05, 0.5]}, cv=3).fit(x, y)
    out["BEST"] = [g.best_params_["C"], g.best_params_["gamma"], g.best_score_]
    out["HELD"] = ms.cross_val_predict(lm.RidgeClassifier(), x, y)
    steps = pipeline.Pipeline([("fill", impute.SimpleImputer(strategy="median")), ("size", p.RobustScaler()), ("model", lm.LogisticRegression(C=0.5, tol=1e-10, max_iter=10000))])
    out["CHANCES"] = steps.fit(x, y).predict_proba(x)
    c = compose.ColumnTransformer([("a", p.StandardScaler(), [0, 2]), ("b", p.MinMaxScaler(), [1])])
    out["COLUMNS"] = c.fit_transform(x)
    said = neighbors.KNeighborsClassifier(5).fit(x, y).predict(x)
    two = (y > 0).astype(float)
    margin = x[:, 0] - x[:, 1]
    out["METRICS"] = [m.f1_score(y, said, average="macro"), m.precision_score(y, said, average="weighted"), m.recall_score(y, said, average="micro"), m.cohen_kappa_score(y, said, weights="quadratic"), m.balanced_accuracy_score(y, said), m.roc_auc_score(two, margin), m.average_precision_score(two, margin), m.roc_auc_score(y, out["CHANCES"], multi_class="ovr"), m.adjusted_rand_score(y, said), m.silhouette_score(x, y)]
    out["ROC"] = m.roc_curve(two, margin)[0]
    out["BOOSTED"] = e.GradientBoostingRegressor(loss="huber", alpha=0.8, n_estimators=10, max_depth=2).fit(x[:, :1], margin).predict(x[:, :1])
    out["SGD"] = np.append(*(lambda s: (s.coef_, s.intercept_))(lm.SGDRegressor(penalty="elasticnet", alpha=0.01, shuffle=False, max_iter=20).fit(x, margin)))
    out["PCA"] = decomposition.PCA(n_components=2).fit(x).explained_variance_ratio_
    return out


if __name__ == "__main__":
    import sklearn
    if not sklearn.__version__.startswith("1.10"):
        sys.exit(f"scikit-learn 1.10 is needed, not {sklearn.__version__}")
    for name in sys.argv[1:] or TOPICS:
        write(name, TOPICS[name]())
        print(name)
