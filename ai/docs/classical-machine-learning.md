# Classical machine learning

The `learn` package is classical machine learning for scikit-learn users, written in Dovy over `tensor`: the same models with the same parameters, `fit` and `predict`, transformers, `Pipeline`, searches, cross-validation and metrics. It is not a binding: nothing runs in Python, and a model fitted with it ships in the program's binary. Each model is checked against scikit-learn 1.10 on the same data by a conformance test ([How it is checked](#how-it-is-checked)).

## A first model

Samples are the rows of a `Tensor<f64>` of shape `[samples, features]`; targets are a `Tensor<f64>` with one value per sample, class labels being whole numbers.

```kotlin dovy
import tensor.{tensor}
import learn.{Pipeline, StandardScaler, LogisticRegression, trainTestSplit, accuracyScore}

fun main() {
    // Petal length and width of two kinds of flower.
    let x = tensor([1.4, 0.2, 1.3, 0.2, 1.5, 0.3, 1.7, 0.4, 1.6, 0.2, 1.4, 0.3,
                    4.7, 1.4, 4.5, 1.5, 4.9, 1.5, 4.0, 1.3, 4.6, 1.5, 4.4, 1.4], [12, 2])
    let y = tensor([0.0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1], [12])
    let (trainX, testX, trainY, testY) = trainTestSplit(x, y, testSize = 0.25, seed = 1)
    let model = Pipeline([StandardScaler()], LogisticRegression())
    model.fit(trainX, trainY)
    print(accuracyScore(testY, model.predict(testX)))
}
```

## Choosing settings

A search tries each setting by cross-validation and keeps the best, fitted again on all the samples. A setting is any value: a number, a tuple or a `value` of your own. Splits keep each class's share for a classifier.

```kotlin dovy
import learn.{GridSearch, SVC, Pipeline, StandardScaler, loadIris, scorer}

fun main() {
    let iris = loadIris()
    let search = GridSearch([(0.1, 0.1), (1.0, 0.1), (10.0, 0.1), (1.0, 1.0)], { p -> Pipeline([StandardScaler()], SVC(C = p.0, gamma = p.1)) }, scoring = scorer("f1_macro"))
    search.fit(iris.x, iris.y)
    print(search.bestParams)
    print(search.bestScore > 0.9)
}
```

What fits a model several times (`crossValScore`, `GridSearch`, `BaggingClassifier`, `StackingClassifier`) takes a function that makes it, where scikit-learn copies the one it is given.

## Texts

A vectorizer turns texts into sparse samples, which keep only the words that are there. `TextPipeline` joins it to a model.

```kotlin dovy
import tensor.{tensor}
import learn.{TextPipeline, TfidfVectorizer, MultinomialNB, englishStopWords}

fun main() {
    let texts = ["The cat slept on the mat", "A dog chased the cat", "Stock prices fell", "Markets and prices rose"]
    let topics = tensor([0.0, 0.0, 1.0, 1.0], [4])
    let model = TextPipeline(TfidfVectorizer(stopWords = englishStopWords()), MultinomialNB())
    model.fit(texts, topics)
    print(model.predict(["my dog slept", "prices of stock"]).toList())
}
```

Every model takes sparse samples, with `fitSparse` and `predictSparse`. `MultinomialNB`, `ComplementNB`, `BernoulliNB`, `LogisticRegression`, `LinearSVC`, `SGDClassifier`, `SGDRegressor` and `TruncatedSVD` work on them as they are; the others on a dense copy.

## What it has

Names are scikit-learn's. Parameters are in camelCase and keep their meaning; the table gives those whose name differs.

| scikit-learn | `learn` |
|---|---|
| `linear_model` | `LinearRegression`, `Ridge`, `RidgeCV`, `RidgeClassifier`, `Lasso`, `LassoCV`, `ElasticNet`, `ElasticNetCV`, `LogisticRegression` (`alpha` is 1 / `C`; `l1Ratio`, `balanced`), `SGDClassifier`, `SGDRegressor`, `Perceptron`, `HuberRegressor`, `PoissonRegressor`, `GammaRegressor`, `TweedieRegressor`, `BayesianRidge`, `RANSACRegressor` |
| `svm`, `kernel_ridge` | `SVC`, `SVR`, `LinearSVC`, `LinearSVR`, `OneClassSVM`, `KernelRidge`, with the kernels `Kernel.Linear`, `Rbf`, `Poly` and `Sigmoid` |
| `neighbors` | `KNeighborsClassifier`, `KNeighborsRegressor`, `RadiusNeighborsClassifier`, `RadiusNeighborsRegressor`, `NearestNeighbors`, `NearestCentroid`, `LocalOutlierFactor`, `KernelDensity` (the Gaussian kernel); `neighbors` for `n_neighbors` |
| `naive_bayes`, `discriminant_analysis` | `GaussianNB`, `MultinomialNB`, `ComplementNB`, `BernoulliNB`, `CategoricalNB`, `LinearDiscriminantAnalysis`, `QuadraticDiscriminantAnalysis` |
| `tree`, `ensemble` | `DecisionTree`, `RandomForest`, `ExtraTrees`, `GradientBoosting`, `HistGradientBoosting`, `AdaBoost`, `Bagging`, `Voting` and `Stacking`, each as `...Classifier` and `...Regressor`, and `IsolationForest`; `trees` for `n_estimators`. Forests grow in parallel on every core, the same whatever the core count |
| `multiclass`, `calibration`, `dummy`, `isotonic` | `OneVsRestClassifier`, `OneVsOneClassifier`, `CalibratedClassifier`, `calibrationCurve`, `DummyClassifier`, `DummyRegressor`, `IsotonicRegression` |
| `neural_network` | `MLPClassifier`, `MLPRegressor`; for larger networks and for a GPU, [layers and models](layers-and-models.md) |
| `cluster`, `mixture` | `KMeans`, `MiniBatchKMeans`, `AgglomerativeClustering`, `DBSCAN`, `HDBSCAN`, `OPTICS`, `MeanShift`, `SpectralClustering`, `AffinityPropagation`, `GaussianMixture`; `clusters` for `n_clusters`, `starts` for `n_init` |
| `decomposition`, `manifold` | `PCA`, `TruncatedSVD`, `NMF`, `KernelPCA`, `FastICA`, `TSNE`, `Isomap`, `ClassicalMDS`, `SpectralEmbedding`, `trustworthiness`; `count` for `n_components` |
| `preprocessing` | `StandardScaler`, `MinMaxScaler`, `MaxAbsScaler`, `RobustScaler`, `Normalizer`, `Binarizer`, `PolynomialFeatures`, `KBinsDiscretizer`, `QuantileTransformer`, `PowerTransformer`, `FunctionTransformer`, `OneHotEncoder`, `OrdinalEncoder`, `LabelEncoder`, `LabelBinarizer`, `MultiLabelBinarizer` |
| `impute`, `compose`, `pipeline` | `SimpleImputer`, `KNNImputer`, `ColumnTransformer`, `FeatureUnion`, `Pipeline(transformers, model)` |
| `feature_extraction` | `CountVectorizer`, `TfidfTransformer`, `TfidfVectorizer`, `HashingVectorizer`, `DictVectorizer` |
| `feature_selection` | `VarianceThreshold`, `SelectKBest`, `SelectPercentile`, `SelectFromModel`, `RFE`, `fClassif`, `fRegression`, `rRegression`, `chi2`, `mutualInfoClassif`, `mutualInfoRegression` |
| `model_selection`, `inspection` | `trainTestSplit`, `KFold`, `StratifiedKFold`, `GroupKFold`, `LeaveOneOut`, `LeaveOneGroupOut`, `ShuffleSplit`, `StratifiedShuffleSplit`, `RepeatedKFold`, `TimeSeriesSplit`, `crossValScore`, `crossValPredict`, `crossValPredictProba`, `GridSearch`, `randomizedSearch`, `learningCurve`, `permutationImportance` |
| `metrics` | For classes: accuracy, precision, recall, F1, F-beta, Jaccard, balanced accuracy, Matthews, kappa, Brier, hinge, top-k, log loss, ROC and precision-recall curves and their areas, `classificationReport`, `confusionMatrix`. For numbers: squared, absolute, median, largest, percentage, logarithmic, pinball, Poisson and gamma errors, R², explained variance. For groups: silhouette, Calinski-Harabasz, Davies-Bouldin, Rand, mutual information, homogeneity, completeness, V-measure, Fowlkes-Mallows. Distances and kernels between samples, DCG and NDCG |
| `datasets` | `loadIris`, `makeBlobs`, `makeMoons`, `makeCircles`, `makeRegression`, `makeClassification` |

Models implement the `Estimator` trait (`fit`, `predict`, `score`), transformers the `Transformer` trait (`fit`, `transform`, `fitTransform`) and clusterings the `Clusterer` trait, so a model of your own takes part in pipelines, searches and votes like the built-in ones.

## What it does not have

- `NuSVC`, `NuSVR`, `Birch`, `BisectingKMeans`, `BayesianGaussianMixture`, `IncrementalPCA`, `IterativeImputer`, `TargetEncoder`, `SplineTransformer`, `QuantileRegressor`, `TheilSenRegressor` and the least-angle models (`Lars`).
- The modules `gaussian_process`, `covariance`, `cross_decomposition`, `semi_supervised`, `random_projection`, `kernel_approximation` and `multioutput`.
- Several targets at once, weights per sample, and `partial_fit`.
- `NaN` outside the imputers and histogram gradient boosting: fill missing values first.

`t-SNE`, `Isomap`, spectral methods and the clusterings that compare all pairs of samples hold a square of the samples in memory: use them for up to a few thousand.

For these, `import py "sklearn"` takes the Python package, name by name.

## Porting scikit-learn code

`import py "sklearn"` binds `learn` under scikit-learn's own names, parameters and defaults, with no Python: `C`, `n_estimators` as `nEstimators`, options as strings, and `coef_` for what a model has learned ([15.10](../../spec/15-interop.md#1510-native-dovy-libraries-first)).

```kotlin dovy
import py "sklearn" as sk

fun main() {
    let iris = sk.load_iris()
    let model = sk.make_pipeline([sk.StandardScaler()], sk.SVC(C = 2.0, kernel = "rbf"))
    model.fit(iris.data, iris.target)
    print(sk.f1_score(iris.target, model.predict(iris.data), average = "macro") > 0.95)
    let search = sk.GridSearchCV({ p -> sk.SVC(C = p["C"] ?? 1.0, gamma = p["gamma"]) }, sk.ParameterGrid(["C": [0.1, 1.0, 10.0], "gamma": [0.1, 1.0]]), cv = 3)
    search.fit(iris.data, iris.target)
    print(search.bestScore_ > 0.95)
}
```

The porting kit's `sklearn` pair (`dovy migrate kit --from python`) is a scikit-learn script and its translation to `learn`, which print the same text.

For code that keeps scikit-learn itself, the typed [`python.sklearn`](../../docs/23-data-science-libraries.md#scikit-learn) binding makes its estimators with the same camelCase parameters, checked by the compiler, with arrays lent without a copy.

## How it is checked

`tests/learn/reference.py` runs scikit-learn 1.10 and writes its results into the conformance tests `learn_*.dovy`, which need no Python. Most results agree to 1e-8 or better; those of iterative solvers to between 1e-4 and 1e-7, since each library stops a little short of the same minimum.

What draws at random cannot give scikit-learn's numbers, as `learn.Random` is not NumPy's generator. Forests, bagging, mini-batch k-means, isolation forests and t-SNE are checked by how well they do. A seed gives the same result on every machine.

## Speed

`bench/ai/learn/` fits the same models on the same data with both libraries, on one thread and on every core; the results are in the [benchmarks](../../bench/README.md) and on the website's benchmark page. It covers linear and logistic regression, trees, forests and k-means; the other models have not been measured.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
