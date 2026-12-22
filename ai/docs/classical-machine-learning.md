# Classical machine learning

The `learn` package is classical machine learning for scikit-learn users, written in Dovy over `tensor`: the same estimators with the same parameters, `fit` and `predict`, transformers, `Pipeline`, cross-validation and metrics. It is not a binding: nothing runs in Python, and a model fitted with it ships in the program's binary. Each estimator is checked against scikit-learn 1.10's results on the same data by a conformance test.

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

## What it has

| scikit-learn | `learn` |
|---|---|
| `LinearRegression`, `Ridge(alpha)` | `LinearRegression()`, `Ridge(alpha)`: `coef`, `intercept` |
| `LogisticRegression(alpha, max_iter, tol)` | `LogisticRegression(alpha, maxIter, tolerance)`: two classes or a softmax over several, L-BFGS; `predictProba` |
| `DecisionTreeClassifier`, `DecisionTreeRegressor` | Same names: `maxDepth`, `minSamplesSplit`, `minSamplesLeaf`, `maxFeatures`, `seed` |
| `RandomForestClassifier`, `RandomForestRegressor` | Same names, `trees` for `n_estimators`: trees grown in parallel on every core, the same forest whatever the core count |
| `KMeans(n_clusters, n_init)` | `KMeans(clusters, starts)`: k-means++ starts, `centres`, `labels`, `inertia` |
| `StandardScaler`, `MinMaxScaler`, `OneHotEncoder`, `LabelEncoder` | Same names; `inverseTransform` where scikit-learn has it |
| `make_pipeline`, `Pipeline` | `Pipeline(transformers, estimator)` |
| `train_test_split`, `KFold`, `cross_val_score` | `trainTestSplit`, `KFold`, `crossValScore` |
| `accuracy_score`, `confusion_matrix`, `precision_recall_fscore_support`, `r2_score`, `mean_squared_error`, `mean_absolute_error`, `log_loss`, `roc_auc_score`, `adjusted_rand_score` | `accuracyScore`, `confusionMatrix`, `precisionRecallF1`, `r2Score`, `meanSquaredError`, `meanAbsoluteError`, `logLoss`, `rocAucScore`, `adjustedRandScore` |

Estimators implement the `Estimator` trait (`fit`, `predict`, `score`) and transformers the `Transformer` trait (`fit`, `transform`, `fitTransform`), so a model of your own takes part in `Pipeline` and `crossValScore` like the built-in ones. Shuffles and bootstrap samples come from `learn.Random` with a seed, so they are the same on every machine, but not the same rows as NumPy's generator draws.

## Porting scikit-learn code

The porting kit's `sklearn` pair (`dovy migrate kit --from python`) is a scikit-learn script and its translation to `learn`, which print the same text. Parameters keep their meaning under camelCase names: `max_depth` is `maxDepth`, `n_clusters` is `clusters`, `n_init` is `starts`, `n_estimators` is `trees`.

## Speed

`bench/ai/learn/` fits the same models on the same data with both libraries, on one thread and on every core; the results are in the [benchmarks](../../bench/README.md) and on the website's benchmark page.

For code that keeps scikit-learn itself, the typed [`python.sklearn`](../../docs/23-data-science-libraries.md#scikit-learn) binding makes its estimators with the same camelCase parameters, checked by the compiler, with arrays lent without a copy.

> **Planned.** `import py "sklearn"` binding `learn`'s facade with scikit-learn's own names ([15.10](../../spec/15-interop.md#1510-native-dovy-libraries-first)).

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
