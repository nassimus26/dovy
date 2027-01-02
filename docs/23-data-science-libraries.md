# Data science libraries

Dovy binds the libraries data work is done with, typed, so a notebook cell or a script is checked when it compiles and the editor completes every call: dataframes, plotting, a Jupyter kernel, SciPy, gradient boosting, Hugging Face, ONNX and OpenCV. Each binding is a package under `python.` that wraps the library through the Python bridge of the [interoperability guide](15-interoperability.md), with arrays lent between Dovy and NumPy without a copy. The table below is the list of what is bound today, and is kept up to date as each binding lands.

## What is bound

| Library | Dovy package | What is typed | Status |
|---|---|---|---|
| NumPy | `python.numpy` | `NdArray` with operators and `@`, reductions, element-wise functions, `linalg`, Dovy lists and tensors lent without a copy | ✅ Bound and tested |
| pandas | `python.pandas` | `DataFrame`, `Series` and `GroupBy`: typed columns, filters with `&` `\|` `~`, group-by, joins, queries, CSV, Parquet and JSON | ✅ Bound and tested |
| Polars | `python.polars` | `DataFrame`, `LazyFrame`, `Series` and expressions (`col`, `lit`, `ifElse`) with Dovy's operators; lazy queries over CSV and Parquet scans | ✅ Bound and tested |
| matplotlib | `python.matplotlib` | `Figure` and `Axes`: lines, scatter, bars, histograms, box plots, images; saved as PNG, SVG or PDF, shown in notebooks | ✅ Bound and tested |
| Plotly | `plotly` | A native package, with no Python: lines, bars, distributions, heat maps, 3-D, maps, markets and more, drawn by plotly.js; grids, second axes, themes; saved as a web page, shown in notebooks ([Interactive charts](#interactive-charts)) | ✅ Native, checked against Plotly for Python 7.3 |
| Jupyter | `dovy jupyter`, `jupyter` | A Dovy kernel: cells compiled with Cranelift, declarations and values kept between cells, figures and tables shown under the cell, completion and inspection from `dovy lsp` | ✅ Working: cells run once, in one process kept between them (macOS, Linux) |
| SciPy | `python.scipy` | `optimize` (with Dovy closures as objectives, models and integrands), `stats`, `sparse`, `signal`, `integrate` | ✅ Bound and tested |
| XGBoost | `python.xgboost`, and `xgboost` over its C API | `Matrix`, typed `Params`, training with early stopping, `Booster` predictions, importances, saving and loading; the `xgboost` package does the same with no Python | ✅ Bound and tested |
| LightGBM | `python.lightgbm`, and `lightgbm` over its C API | `Dataset`, typed `Params`, training with early stopping, `Booster` predictions, importances, saving and loading; the `lightgbm` package does the same with no Python | ✅ Bound and tested |
| ONNX and ONNX Runtime | `python.onnx`, and `onnxruntime` over its C API | Inference sessions on any `.onnx` model; Dovy's `ml` layers exported to ONNX and imported back; the `onnxruntime` package runs models and exports convolutions, normalization and attention with no Python | ✅ Bound and tested |
| Hugging Face | `python.huggingface` | `tokenizers` (typed encodings, training, files), Hub downloads, `transformers` pipelines with typed results | ✅ Tokenizers and Hub tested; 🔄 pipelines written, not yet tested (they need PyTorch) |
| OpenCV | `python.opencv` | `Image` (files, colour, resizing, filters, edges, thresholds, contours, drawing, face cascades), `VideoReader`, `VideoWriter` | ✅ Bound and tested |
| scikit-learn | `learn` | A native port in Dovy of scikit-learn: linear and generalized linear models, support vector machines, nearest neighbours, naive Bayes, trees, forests and boosting, clustering, PCA and other decompositions, t-SNE, scalers, encoders and imputers, text vectorizers over sparse samples, searches, cross-validation and metrics ([Classical machine learning](../ai/docs/classical-machine-learning.md)) | ✅ Native, checked against scikit-learn 1.10; the guide lists what is left out |
| scikit-learn itself | `python.sklearn` | Estimators made by typed functions with scikit-learn's defaults (`logisticRegression(alpha, maxIter)`, `randomForestClassifier(trees, maxDepth, seed)`, ...): `Regressor`, `Classifier`, `Clusterer` and `Transformer`, pipelines, `trainTestSplit`, `crossValScore`, metrics | ✅ Bound and tested |

XGBoost, LightGBM and ONNX Runtime are also bound through their C APIs, as the Kafka client binds librdkafka: the `xgboost`, `lightgbm` and `onnxruntime` packages of this repository (`src/packages/`), so a model trained in a notebook runs in a Dovy binary with no Python ([Serving models with no Python](#serving-models-with-no-python)). Next: a Jupyter kernel that keeps one running process instead of running earlier cells again (see [Notebooks](#notebooks)), and Hugging Face pipelines tested against a model with PyTorch.

## Installing the libraries

Each binding uses the library from the project's `[python-dependencies]` (12.11), which `dovy` installs into the project's own environment:

```toml
[python-dependencies]
numpy = ">=2.0"
pandas = ">=2.2"
polars = ">=1.0"
matplotlib = ">=3.8"
scipy = ">=1.13"
scikit-learn = ">=1.10"
xgboost = ">=2.0"
lightgbm = ">=4.0"
onnx = ">=1.16"
onnxruntime = ">=1.18"
tokenizers = ">=0.19,<1"       # 1.0 has no training and no offsets
opencv-python-headless = ">=4.10"
```

Every package has `ready()`, which says whether its library can be imported, and `.py` on each wrapped object for the parts of the library not typed here, as a `dyn`.

## Dataframes

`pandas.columns()` and `polars.columns()` build a frame one typed column at a time. Numbers reach the library through NumPy's view of Dovy's own buffer. A Polars series and the array it came from share memory both ways; pandas copies once into its own blocks.

```kotlin dovy preview
import dovy.interop.python.polars
import dovy.interop.python.polars.{col, lit}

fun main() {
    let df = polars.columns()
        .add("city", ["Paris", "Lyon", "Paris", "Nice"])
        .add("price", [10.0, 8.0, 12.0, 20.0])
        .add("qty", [3, 5, 2, 7])
        .frame()
    let sales = df.withColumns([(col("price") * col("qty")).alias("revenue")])
        .filter(col("qty").gt(2) & col("city").ne("Nice"))
    print(sales.col("revenue").toFloats())
    let byCity = df.groupBy(["city"]).agg([col("price").mean().alias("avg"), col("qty").sum().alias("n")])
    print(byCity.records())
    let sizes = df.lazy()
        .filter(col("price").ge(10.0))
        .select([col("city"), polars.ifElse(col("qty").gt(4), lit("big"), lit("small")).alias("size")])
        .collect()
    print(sizes.ok()?.col("size").toStrings())
}
```

```text
[30, 40]
[[city: Paris, avg: 11, n: 5], [city: Lyon, avg: 8, n: 5], [city: Nice, avg: 20, n: 7]]
[small, small, big]
```

pandas reads the same way: `df.filter(df.col("temp").gt(10.0) & df.col("city").ne("Nice"))`, `df.groupBy(["city"]).agg(["temp": "mean", "sold": "sum"])`, `df.withColumn("revenue", df.col("sold") * 2.5)`, `df.query("sold > 2")`, and `pandas.readCsv(path)`, which returns a `Result`.

## Plotting

```kotlin dovy preview
import dovy.interop.python.matplotlib

fun main() {
    let fig = matplotlib.grid(1, 2, width = 8.0, height = 3.0)
    let xs = [0.0, 1.0, 2.0, 3.0]
    fig.axes[0].line(xs, [0.0, 1.0, 4.0, 9.0], label = "x²").scatter(xs, [1.0, 2.0, 3.0, 4.0], label = "x + 1").legend().grid()
    fig.axes[1].bar(["a", "b", "c"], [3, 5, 2]).ylabel("count")
    fig.title("Demo").tight()
    _ = fig.save("demo.png")
    fig.close()
}
```

Figures are drawn without a window, so the same code runs on a server. `fig.svg()` and `fig.png()` give the figure as text or bytes, and the last expression of a notebook cell that is a figure is drawn under the cell.

## Interactive charts

The `plotly` package (`src/packages/plotly`) makes charts that zoom, pan and answer the pointer. A Plotly figure is a JSON document that the plotly.js library draws in the browser; the package writes that document in Dovy, so neither the program nor its machine needs Python. Add it with a `path` dependency on this repository's `src/packages/plotly`.

```kotlin dovy preview
import dovy.plotly
import dovy.plotly.{Dash}

fun main() {
    let days = ["2027-01-01", "2027-01-02", "2027-01-03", "2027-01-04"]
    let fig = plotly.subplots(1, 2, titles = ["Orders", "By country"])
        .add(plotly.bar(days, [12, 18, 9, 21], name = "Orders"))
        .add(plotly.line(days, [10.0, 12.5, 12.0, 15.0], name = "Average").stroke(dash = Dash.Dotted, width = 3))
        .add(plotly.pie(["France", "Spain", "Italy"], [30, 18, 12], hole = 0.4), col = 2)
        .title("The week")
        .yaxis(title = "Orders")
    _ = fig.save("week.html")
}
```

- **Charts.** `line`, `scatter`, `area`, `bar`, `waterfall`, `funnel`; `histogram`, `histogram2d`, `box`, `violin`; `heatmap`, `contour`; `surface`, `scatter3d`, `mesh3d`; `pie`, `sunburst`, `treemap`, `sankey`; `candlestick`, `ohlc`; `polar`, `geo`, `streetMap`, `choropleth`; `table`, `indicator`. `scatter(..., gl = true)` draws on the graphics card, for tens of thousands of points.
- **Everything else of plotly.js** is reached by its name in [Plotly's reference](https://plotly.com/javascript/reference/): `plotly.trace("icicle")` makes any kind of chart, and `set("marker.line.width", 2)` on a chart or a figure sets any attribute. These names are not checked by the compiler.
- **Places.** `subplots(rows, cols)` has the places of Python's `make_subplots`. In plotly.js's names a place keeps its number in the grid, so the axes of row 2, column 1 of a 2 by 2 figure are always `xaxis3` and `yaxis3`. `add(chart, secondary = true)` draws on a second y axis.
- **Pages.** `save` and `html` make a whole page, and `fragment` a part to put in a page of yours, where several figures load plotly.js once. plotly.js comes from Plotly's servers, checked against its hash. For a page that needs no network, give it the file: `fig.save("week.html", plotly.script("plotly.min.js")?)`, which adds about 5 MB.
- **Images.** The package writes no PNG, SVG or PDF: plotly.js draws only in a browser, where the camera button of a figure saves a PNG. For images made by a program, use `python.matplotlib`.

In a notebook, a figure that ends a cell is drawn under it.

## Notebooks

`dovy jupyter install` registers the Dovy kernel with Jupyter (JupyterLab, Notebook, VS Code), for the Python that `DOVY_PYTHON` names, or `python3`; `--prefix` installs it into a virtual environment instead. The kernel needs `ipykernel`.

The kernel owns one process for the notebook. Each cell is compiled with Cranelift into a library that this process loads, so a cell runs once, and functions, types and values carry from cell to cell:

- Imports are gathered at the top, and each is kept once.
- Declarations (functions, types, constants) are kept by name: declaring `fun f` again in a later cell replaces it for the cells after. A value whose type is declared again is let go, with a note.
- A value bound at the top of a cell stays, and a `var` is one variable for every cell and closure that names it. A cell may bind a name again.
- A resource opened with `use` stays open until its name is bound again, and a task started in `TaskScope.root` keeps running between cells.
- The value of a cell's last expression is shown under it: a figure as SVG, a pandas or Polars frame as a table, an OpenCV image as a PNG, anything else as text. A type of your own gets a look of its own by implementing `jupyter.Rich`, with `jupyter.html`, `markdown`, `svg` or `png`.
- A cell that does not compile, or fails while it runs, shows the error and none of its names are kept; the earlier cells' values are as they were, but for what the cell had already changed in them.
- Interrupting stops the cell at its next wait and keeps the session. A cell that never waits is stopped by ending the process, and the kernel says that its values are gone. Restarting the kernel begins an empty session.

While a cell is written, the kernel answers Jupyter's completion and inspection requests (Tab and Shift-Tab) from `dovy lsp`, run for as long as the kernel lives, over the kept cells and the cell as typed (`dovy jupyter compose` places it after them): members after `.`, names in scope, signatures and the types of values.

This holds on macOS and on Linux with glibc. On Windows and on Linux with musl the kernel runs the cells before the new one again with their output hidden, so a cell that writes a file or draws random numbers does so again at each later cell.

The [notebook tutorial](../tutorials/17-notebooks.md) goes through a session, cell by cell.

## SciPy

Objectives, models and integrands are Dovy closures. SciPy calls them through one C callback that finds the closure in the calling fiber's context, so a closure may capture what it needs and runs as compiled Dovy:

```kotlin dovy preview
import dovy.interop.python.scipy

fun main() {
    let target = [3.0, -1.0]
    let m = scipy.minimize({ x -> (x[0] - target[0]) * (x[0] - target[0]) + (x[1] - target[1]) * (x[1] - target[1]) }, [0.0, 0.0])
    print(m.ok()?.success)
    print(scipy.root({ x -> x * x - 2.0 }, 0.0, 2.0).ok())
    let line = scipy.curveFit({ x, p -> p[0] * x + p[1] }, [0.0, 1.0, 2.0, 3.0], [1.0, 3.0, 5.0, 7.0], [1.0, 0.0])
    print(scipy.integrate({ x -> x * x }, 0.0, 3.0).ok())
    let a = scipy.sparse([0, 1, 2], [0, 1, 2], [2.0, 4.0, 8.0], [3, 3])
    print("${a.nnz} ${a.indptr.toInts()}")
}
```

`scipy.describe`, `ttest`, `pearson`, `spearman`, `kstest` and `distribution("norm", loc = 0.0, scale = 1.0)` cover statistics; `sparse`, `csr` (from its three arrays, shared), `speye` and `spsolve` sparse matrices, with `@`; `butter`, `filtfilt`, `lfilter`, `findPeaks`, `welch` and `convolve` signals.

## scikit-learn

The native [`learn`](../ai/docs/classical-machine-learning.md) package needs no Python. For code that keeps scikit-learn, `python.sklearn` makes each estimator with a typed function, so a misspelt parameter or a wrong type is a compile error:

```kotlin dovy preview
import dovy.interop.python.numpy
import dovy.interop.python.sklearn

fun main() {
    let x = numpy.randn([200, 2], seed = 1)
    let y = numpy.array(x.sum(axis = 1).toFloats().map { if it > 0.0 { 1.0 } else { 0.0 } })
    let (xTrain, xTest, yTrain, yTest) = sklearn.trainTestSplit(x, y, seed = 0).orFail("split")
    let model = sklearn.classifierPipeline([sklearn.standardScaler()], sklearn.logisticRegression(alpha = 0.01))
    print(model.fit(xTrain, yTrain).orFail("fit").score(xTest, yTest))
    print(sklearn.crossValScore(sklearn.randomForestClassifier(trees = 50, seed = 0), x, y, folds = 5).ok())
}
```

Fitting bad input, such as labels of one class only, returns scikit-learn's error.

## Gradient boosting

```kotlin dovy preview
import dovy.interop.python.numpy
import dovy.interop.python.xgboost
import dovy.interop.python.lightgbm

fun main() {
    let x = numpy.randn([200, 2], seed = 1)
    let y = x.sum(axis = 1)
    let model = xgboost.train(xgboost.Params(maxDepth = 4, eta = 0.3), xgboost.matrix(x, y), rounds = 50).ok()
    print(model?.predict(xgboost.matrix(x)).shape)
    let lgb = lightgbm.train(lightgbm.Params(numLeaves = 8), lightgbm.dataset(x, y), rounds = 100).ok()
    print(lgb?.importance())
}
```

Training on bad input, such as an unknown objective, returns XGBoost's or LightGBM's error. `fromFrame` takes a pandas frame and keeps its column names.

## ONNX

`onnx.session(path)` runs any ONNX model with ONNX Runtime, on the first execution provider this machine has. Dovy's own `ml` layers go to ONNX and come back:

```kotlin dovy preview
import dovy.interop.python.numpy
import dovy.interop.python.onnx
import dovy.ai.ml.{Layer, Linear, ReLU, Tanh, Sequential}

fun main() {
    let layers: List<any Layer> = [Linear(3, 4, seed = 1), ReLU(), Linear(4, 2, seed = 2), Tanh()]
    let model = onnx.export(layers, inputs = 3).ok() ?? fail("export")
    print(model.ops)                               // [Gemm, Relu, Gemm, Tanh]
    _ = model.save("net.onnx")
    let s = onnx.session("net.onnx").ok() ?? fail("session")
    print(s.inputs[0].shape)                       // [-1, 3]: any batch size
    let back = onnx.importLayers("net.onnx").ok() ?? []
    print(Sequential(back).forward(...))           // the same outputs as `layers`
}
```

Export covers `Linear`, `ReLU`, `Tanh`, `Sigmoid` and `GELU` (opset 20). Import reads `Gemm`, `MatMul` then `Add`, and those activations.

## Hugging Face

```kotlin dovy preview
import dovy.interop.python.huggingface

fun main() {
    let tok = huggingface.tokenizer("bert-base-uncased").ok() ?? fail("tokenizer")
    let e = tok.encode("Dovy compiles ahead of time")
    print("${e.tokens} ${e.ids} ${e.attentionMask}")
    let classify = huggingface.pipeline("text-classification").ok() ?? fail("pipeline")
    print(classify.classify("I love this language").ok())
    let onnxFile = huggingface.download("org/model", "model.onnx")
}
```

`trainBpe` trains a tokenizer on your own texts. Pipelines (`classify`, `generate`, `embed`, `answer`) need PyTorch as well as `transformers`; to run a model without PyTorch, download its ONNX export with `download` and run it with `python.onnx`.

## Serving models with no Python

The `xgboost`, `lightgbm` and `onnxruntime` packages bind the libraries' C APIs directly, as the `kafka` package binds librdkafka, so the program is a Dovy binary linked to the library and nothing else. They read the files the Python packages write: a model trained in a notebook with `python.xgboost`, `python.lightgbm` or PyTorch is served this way. Add the package with a `path` dependency on this repository's `src/packages/` (or from its registry once published) and install the library: `brew install xgboost lightgbm onnxruntime`, the distribution's packages, or the shared library of the official release in `/usr/local/lib`.

```kotlin dovy preview
import dovy.xgboost
import dovy.lightgbm
import dovy.onnxruntime
import dovy.onnxruntime.{Feed}
import dovy.ai.ml.{Layer, Conv2d, BatchNorm2d, ReLU, MaxPool2d, Flatten, Linear}
import dovy.ai.tensor.{tensor}

fun main() {
    let x = tensor([f32(0.1), f32(0.7), f32(0.4), f32(0.2)], [2, 2])
    let booster = xgboost.load("model.json").orFail("load")         // saved by Python's XGBoost
    print(booster.predict(xgboost.Matrix.of(x).orFail("matrix")))
    let trees = lightgbm.load("model.txt").orFail("load")             // LightGBM's text format
    print(trees.predict(x))

    // Any ONNX model, through ONNX Runtime's C API.
    let s = onnxruntime.Session.open("model.onnx").orFail("open")
    print(s.inputs)                                                   // names, element types, shapes
    let outs = s.run([("input_ids", Feed.Int64([101, 2023, 102], [1, 3]))])

    // Dovy's own layers written as ONNX, with no Python and no protobuf library.
    let layers: List<any Layer> = [Conv2d(1, 4, 3, padding = 1), BatchNorm2d(4), ReLU(), MaxPool2d(2), Flatten(), Linear(4 * 14 * 14, 10)]
    let model = onnxruntime.export(layers, [-1, 1, 28, 28]).orFail("export")
    _ = model.save("net.onnx")
}
```

`xgboost.train` and `lightgbm.train` train too, with the same typed `Params` as the Python bindings and early stopping on a validation set (the model keeps its trees up to the best round). `onnxruntime.export` writes `Linear`, `ReLU`, `Tanh`, `Sigmoid`, `GELU`, `SiLU`, `Conv2d`, `MaxPool2d`, `AvgPool2d`, `GlobalAvgPool`, `Flatten`, `BatchNorm2d` and `LayerNorm` (as in evaluation), self-attention (`MultiHeadAttention`, causal for a fixed number of positions) and `Dropout` (as nothing); its tests run each through ONNX Runtime and compare with Dovy's own outputs.

## Images and video

```kotlin dovy preview
import dovy.interop.python.opencv
import dovy.interop.python.opencv.{Rect, rgb}

fun main() {
    let img = opencv.read("photo.jpg").ok() ?? fail("read")
    let shapes = img.gaussianBlur(5).threshold(0.0, otsu = true).contours()
    let marked = img.copy()
    for s in shapes {
        marked.rectangle(img.boundingRect(s), rgb(255, 0, 0))
    }
    _ = marked.write("marked.jpg")
    let video = opencv.video("clip.mp4").ok() ?? fail("video")
    video.each { frame -> print(frame.mean()) }
}
```

`image.array` is the pixels as an `NdArray` sharing the image's memory, and `opencv.fromArray` makes an image of an array. `faces()` returns a `Result`, since some OpenCV builds leave out the cascades it reads.
