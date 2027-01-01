# API reference

The packages of Dovy-AI that work today, with their main declarations. Their sources, with a comment on every public declaration, are [src/std/tensor](../../src/std/tensor), [src/std/ml](../../src/std/ml) and `src/std/math/diff.dovy`.

## tensor

| Declaration | What it does |
|---|---|
| `Tensor<T>` | An n-dimensional array of `f32`, `f64`, `f16`, `bf16` or `Int`: `shape`, `item()`, `toList()`, `row`, `rows`, `slice`, `t`, `transposed`, `reshaped`, `contiguous`, `map`, arithmetic, `@`, `sum`, `mean`, `max`, `min`, `argmax`, `softmax`, `scaledSoftmax`, `softmaxBackward`, `relu`, `tanh`, `toF32`, `toF16`, `toBf16` |
| `RaggedTensor<T>` | Rows of different lengths in one buffer with offsets: `ragged`, `fromPadded`, `row`, `lengths`, arithmetic, `matmul`, `rowSums`, `rowMeans`, `rowMax`, `lastItems`, `softmax`, `padded`, `mask`, `raggedAttention` |
| `tensor`, `vector`, `matrix`, `scalar` | Tensors from values |
| `zeros`, `ones`, `full`, `eye`, `arange` | Filled tensors |
| `randn`, `uniform` | Random tensors from a seed |
| `expOf`, `logOf`, `sinOf`, `cosOf`, `tanhOf` | Element-wise functions |
| `loadNpy`, `saveNpy`, `openNpy`, `NpyRows`, `encodeNpy`, `decodeNpy` | NumPy files |
| `floatToHalf`, `halfToFloat`, `floatToBf16`, `roundedToHalf`, `roundedToBf16` | Half-precision conversions |

## math.diff

| Declaration | What it does |
|---|---|
| `@Differentiable` | Asks the compiler to write a function's derivative |
| `@Derivative(of = f)` | Supplies a derivative by hand |
| `@Checkpoint`, `@MemoryBudget(bytes)` | Recomputation instead of keeping ([Memory](memory.md)) |
| `grad`, `valueAndGrad`, `vjp`, `jvp`, `jacobian` | Derivatives ([Automatic differentiation](automatic-differentiation.md)) |
| `valueAndStep(f, optimizer, wrt)` | A training step with the optimizer applied inside the backward pass |
| `exp`, `log`, `sin`, `cos`, `tanh`, `sqrt` | Differentiable scalar functions |

## ml

| Declaration | What it does |
|---|---|
| `Layer` | The trait of layers: `forward`, `backward`, `named`, `buffers`, `parameters`, `train` |
| `Parameter` | A weight with its `value` and `grad`; `zeroGrad()` |
| `Linear`, `Conv2d`, `BatchNorm2d`, `MaxPool2d`, `AvgPool2d`, `GlobalAvgPool`, `Flatten`, `LayerNorm`, `Embedding`, `PositionalEmbedding`, `MultiHeadAttention`, `Dropout`, `ReLU`, `Tanh`, `GELU`, `Sigmoid`, `Residual`, `Sequential` | Layers ([Layers and models](layers-and-models.md)) |
| `linear`, `gelu`, `sigmoid`, `layerNorm`, `attention`, `conv2d`, `maxPool2d`, `mseLoss`, `crossEntropyLoss` | Differentiable functions |
| `mse`, `crossEntropy`, `binaryCrossEntropy`, `Loss` | Losses with the gradient of the prediction |
| `SGD`, `Adam`, `clipGradients`, `cosineRate` | Optimizers and schedules |
| `Precision`, `product`, `LossScaler` | Mixed precision ([Training](training.md)) |
| `Batches`, `FileBatches` | Data loading on fibers |
| `save`, `load`, `saveTensors`, `loadTensors`, `loadTorch`, `fromTorch`, `CheckpointError` | Checkpoints in safetensors |
| `gradients`, `projectConflicts` | Per-task gradients and PCGrad |
| `dataParallel`, `DataParallel` | Training over the cores |
| `ml.distributed`: `splitRows`, `shipRows`, `shipParameters`, `ship`, `workerStep`, `gather`, `Shipment`, `WorkerResult` | Training over a cluster |


---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
