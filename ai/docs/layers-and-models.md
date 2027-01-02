# Layers and models

The `ml` package gives the building blocks of a model, on the CPU and on Apple GPUs through Metal: layers with their backward passes, losses, optimizers, schedules and checkpoints. Layers keep PyTorch's weight layouts and parameter names, so a model and its checkpoints move between the two.

## Layers

| Layer | Input shape | Notes |
|---|---|---|
| `Linear(inputs, outputs, seed)` | `[..., inputs]` | Weight `[outputs, inputs]` as in PyTorch, He initialisation |
| `Conv2d(channels, filters, kernel, stride, padding, seed)` | `[batch, channels, height, width]` | im2col onto the matrix product; keeps its input, not the unfolded input, and unfolds parts of the batch in both passes, several on the cores at once, holding at most `unfoldLimit` unfolded values (256 MB by default; smaller trades speed for memory) |
| `Conv1d(channels, filters, kernel, stride, padding, seed)` | `[batch, channels, length]` | |
| `ConvTranspose2d(channels, filters, kernel, stride, padding, seed)` | `[batch, channels, height, width]` | Upsampling convolution |
| `BatchNorm2d(channels)` | `[batch, channels, h, w]` | Running statistics kept as buffers; `SyncBatchNorm2d` shares them across data-parallel replicas |
| `GroupNorm(groups, channels)` | `[batch, channels, ...]` | |
| `PixelShuffle(factor)` | `[batch, channels, h, w]` | |
| `MaxPool2d`, `AvgPool2d`, `GlobalAvgPool`, `Flatten` | `[batch, channels, h, w]` | |
| `MaxPool1d/2d/3d(kernel, stride, padding, dilation, ceilMode)`, `AvgPool1d/2d/3d(kernel, stride, padding, ceilMode, countIncludePad, divisorOverride)` | `[N, C, ...]` | PyTorch's options; `indices` after `forward` holds where each maximum came from within its channel, for `MaxUnpool1d/2d/3d(...).unpool(y, indices)` |
| `AdaptiveAvgPool1d/2d/3d(outputSize)`, `AdaptiveMaxPool1d/2d/3d`, `LPPool1d/2d(normType, kernel, stride, ceilMode)` | `[N, C, ...]` | `outputSize` is a `List<Int>` for 2d and 3d; 0 keeps the input's size |
| `Upsample(size, scaleFactor, mode, alignCorners)`, `interpolate(x, ...)` | `[N, C, ...]` | `Interpolation.Nearest`, `Linear`, `Bilinear`, `Bicubic` (PyTorch's `A = -0.75`), `Trilinear` |
| `PixelUnshuffle(r)`, `ZeroPad2d`, `ConstantPad2d`, `ReflectionPad1d/2d/3d`, `ReplicationPad1d/2d/3d`, `CircularPad2d`, `pad(x, padding, mode, value)` | `[N, C, ...]` | Paddings from the last dimension back, as `F.pad`: `[left, right, top, bottom]` |
| `LayerNorm(size)` | `[..., size]` | |
| `Embedding(count, size, seed, padding, maxNorm, normType, scaleGradByFreq, sparse)` | indices | PyTorch's options; with `sparse`, the gradient is the rows read (`sparseGrad`, a `RowGradient`) for `SparseAdam` |
| `EmbeddingBag(count, size, mode, maxNorm, normType, padding, includeLastOffset, seed)` | `bag(ids, offsets, perSampleWeights)`, or `[bags, n]` ids | `BagMode.Sum`, `Mean`, `Max`; `oneHot(indices, classes)` gives `f32` rows |
| `PositionalEmbedding(positions, size, seed)` | `[batch, positions, size]` | |
| `MultiHeadAttention(size, heads, causal, seed)` | `[batch, positions, size]` | Batch first, separate query, key and value projections; causal by default |
| `scaledDotProductAttention(query, key, value, mask, causal, scale)` and its `...Apply` with the pullback | `[batch, heads, positions, d]` | PyTorch's call; fewer key and value heads than query heads is grouped-query attention (`enable_gqa`); `mask` is additive (`MASKED`, `slidingWindowMask`, `alibiBias`) |
| `GroupedQueryAttention(size, heads, kvHeads, causal, rotary, window, ropeBase, useBias)` | `[batch, positions, size]` | LLaMA-style attention: `q_proj`, `k_proj`, `v_proj`, `o_proj` without biases; `step(x, cache)` generates through a `KVCache` |
| `RotaryEmbedding(dim, base, interleaved)` | `[..., positions, dim]` | `rotate(x, offset)` and `backward(grad, offset)`; halves as Hugging Face's `rotate_half`, or neighbouring pairs when `interleaved` |
| `Dropout(rate, seed)` | any | Off after `train(false)` |
| `ReLU`, `Tanh`, `GELU`, `SiLU`, `Sigmoid` | any | |
| `LeakyReLU(negativeSlope)`, `PReLU(numParameters, init)`, `ELU(alpha)`, `SELU`, `CELU(alpha)`, `ReLU6`, `Hardtanh(minVal, maxVal)`, `Hardswish`, `Hardsigmoid`, `Mish`, `Softplus(beta, threshold)`, `Softsign`, `Tanhshrink`, `LogSigmoid` | any | PyTorch's arguments and defaults; `PReLU` learns one slope, or one per channel (axis 1) under the name `weight` |
| `Conv1d`, `Conv2d`, `Conv3d(channels, filters, kernel, stride, padding, dilation, groups, useBias, paddingMode)` | `[N, C, ...]` | PyTorch's options: `padding = SAME`, `groups = channels` for depthwise, `PaddingMode.Reflect`, `Replicate`, `Circular`; `useBias` is PyTorch's `bias`. With an option set, the layer runs through a general loop, slower than the unfolded products of the plain case |
| `ConvTranspose1d`, `ConvTranspose2d`, `ConvTranspose3d(channels, filters, kernel, stride, padding, outputPadding, groups, useBias, dilation)` | `[N, C, ...]` | Weight `[channels, filters / groups, ...]`, as PyTorch's |
| `Unfold(kernelSize, dilation, padding, stride)`, `Fold(outputSize, ...)` | `[N, C, H, W]`; `[N, C * k * k, L]` | The windows of an image as columns, and back |
| `BatchNorm1d(numFeatures, eps, momentum, affine, trackRunningStats)`, `BatchNorm3d`, `InstanceNorm1d/2d/3d` | `[N, C]` or `[N, C, L]`; `[N, C, D, H, W]`; `[N, C, ...]` | PyTorch's defaults (`InstanceNorm` has no `weight`, `bias` or running statistics unless asked) and checkpoint names |
| `RMSNorm(normalizedShape, eps, elementwiseAffine)`, `LocalResponseNorm(size, alpha, beta, k)` | `[..., normalizedShape]`; `[N, C, ...]` | `RMSNorm`'s `eps` is the `f32` machine epsilon by default, as PyTorch's |
| `Softmax(dim)`, `LogSoftmax(dim)`, `Softmin(dim)` | any | `LogSoftmax` subtracts the largest element first, so it stays finite where `softmax(x).log()` would not |
| `GLU(dim)`, `SwiGLU(dim)`, `GeGLU(dim)` | even along `dim` | The halves `a` and `b`: `a * sigmoid(b)`, `a * silu(b)`, `a * gelu(b)` |
| `Residual(layer)` | any | Adds its input to the layer's output |
| `Sequential([...])` | | Chains layers |
| `normalize(x, p, dim)`, `cosineSimilarity(a, b, dim)`, `pairwiseDistance(a, b, p)`, `gumbelSoftmax(logits, tau, hard)`, `affineGrid(theta, size)`, `gridSample(x, grid, mode, padding, alignCorners)`, `dropout2d(x, p)`, `functionalCall(model, ["weight": w], x)` | | `torch.nn.functional`'s functions; each gives its result and its pullback |
| `quantizePerChannel(w, axis, bits)`, `quantizePerGroup(w, groupSize, bits)`, `QuantizedLinear.fromLinear(linear, bits, groupSize)`, `QATLinear(in, out)`, `FakeQuantize(observer)`, `toFloat8(x, Float8.E4M3, scale)`, `float8Product(a, b)`, `unpackInt4(qweight, qzeros, scales, inputs, outputs, groupSize, packing)` | | Quantization as PyTorch computes it: scales and zero points from min-max observers, rounding half to even, the straight-through gradient |
| `ModuleList([...])`, `ModuleDict(["name": layer])`, `Identity()`, `Bilinear(in1, in2, outputs, useBias)` | | Containers named `0.weight` and `name.weight`, as PyTorch's; `Bilinear` takes two inputs (`forward2`, `apply2`) |
| `freeze(layer)`, `unfreeze`, `trainable(model)`, `Hooked(layer, before, after, onGradient)` | | Frozen parameters gather no gradient; build the optimizer over `trainable(model)`; hooks watch without changing |
| `AveragedModel(parameters, decay)`, `SWALR(optimizer, swaLr, annealEpochs, anneal)` | | Moving average with `decay`, stochastic weight averaging without; `copyTo` puts the averages in a model |
| `l1Unstructured(p, amount)`, `lnStructured(p, amount, norm, dim)`, `globalUnstructured(ps, amount)`, `randomUnstructured` | | Each gives a `Pruning` whose `apply()` zeros the pruned weights again after an optimizer step |
| `RNN(inputs, hidden, layers, nonlinearity, bidirectional, seed)`, `GRU(inputs, hidden, layers, seed, bidirectional)`, `LSTM(...)` | `[batch, positions, inputs]` | Batch first, PyTorch's gate order; `RNNCell`, `GRUCell` and `LSTMCell` for one step; states `[layers * directions, batch, hidden]`; `runPacked(packPadded(x, lengths))` runs sequences of different lengths, and the last states are each sequence's own |
| `TransformerEncoderLayer`, `TransformerDecoderLayer` | `[batch, positions, size]` | As in PyTorch |
| `ColumnLinear`, `RowLinear`, `ShardedAttention` | | Tensor and sequence parallel versions, for training across GPUs and machines |

Every layer implements the `Layer` trait: `forward`, `backward`, `named` (its parameters under PyTorch's names), `buffers`, `parameters` and `train(on)`; layers with matrix products also take `autocast(precision)`.

### Coming next: the rest of PyTorch's layers

The list above is not yet PyTorch's breadth. The next step (spec [14.10](../../spec/14-numerics-and-ai.md#1410-the-layer-library-pytorchs-breadth)) adds, under PyTorch's names: mixture of experts, FP8 products on FP8 hardware, and the layers that hold weights as functions taking them. Each is tested against PyTorch's output and loads from its checkpoints.

## Running on every device, and using what one device does best

Every layer runs on the CPU, CUDA, ROCm, Metal, Vulkan and WebGPU from the same code. Where a platform has a faster implementation (cuDNN and FlashAttention-style kernels on NVIDIA, MPSGraph on Apple, MIOpen on AMD) the layer uses it automatically. Your own code can also use one platform's features directly (spec 27.7, *Backend-specific operations*, which says what is built):

- `gpu.cuda`, `gpu.rocm`, `gpu.metal`, `gpu.vulkan` and `gpu.webgpu` have what the threads of a warp, a wave, a SIMD group or a subgroup can do together. Planned: tensor-core instructions, TMA, cuBLASLt epilogues; `simdgroup_matrix`, MPSGraph and the Neural Engine; cooperative matrices.
- `dev.has(Feature.Fp8)`, `dev.cuda?.computeCapability` tell what the device supports.
- `@Kernel(variantOf = matmul, on = Cuda, minCapability = sm_90)` gives a kernel a faster version for one platform; the portable one runs everywhere else, and tests compare them.
- `@Op` declares your own tensor operation with its derivative and one implementation per backend, as `torch.library` and CUDA extensions do, with no C++.
- Existing `.cubin`, `.ptx` and `.metallib` files, and CUDA C++ or Metal sources, load and build from `dovy.toml`.

## Losses

`mse`, `crossEntropy` (on logits, with class indices) and `binaryCrossEntropy` (from logits, stable for large ones) return a `Loss` with its `value` and `grad`, the gradient of the prediction, which `model.backward(loss.grad)` sends back through the model.

The other losses of `torch.nn` keep PyTorch's names, arguments and defaults, and take a `reduction` (`Reduction.Mean`, `Sum` or `BatchMean`):

| Loss | Input | Notes |
|---|---|---|
| `l1`, `smoothL1(beta)`, `huber(delta)` | any, with a target of the same shape | |
| `crossEntropy(logits, labels, weight, ignoreIndex, labelSmoothing)` | `[N, C]` logits | Class weights divide the mean by the weights of the rows kept |
| `nll(logProbs, labels, weight, ignoreIndex)` | `[N, C]` log probabilities | After `logSoftmax` |
| `kl(logProbs, target, reduction, logTarget)` | any | PyTorch's default `Mean` divides by the element count; `BatchMean` gives the divergence |
| `binaryCrossEntropyWithLogits(logits, target, weight, reduction, posWeight)` | any | `posWeight` has one element per class (the last dimension) |
| `multiLabelSoftMargin`, `hingeEmbedding`, `poissonNll`, `focal`, `dice` | any | `focal` is RetinaNet's, `dice` one minus the soft Dice coefficient |
| `marginRanking`, `cosineEmbedding`, `tripletMargin`, `gaussianNll` | two or three inputs | Return a `MultiLoss`, with one gradient per input in `grads` |
| `ctc(logProbs, targets, inputLengths, blank)` | `[T, N, C]` log probabilities | `targets` is a list of label lists; the gradient is PyTorch's | The `@Differentiable` forms are `mseLoss` and `crossEntropyLoss` ([Automatic differentiation](automatic-differentiation.md)).

## Optimizers

| Optimizer | Notes |
|---|---|
| `SGD(parameters, rate, momentum)` | |
| `Adam(parameters, rate)` | `weightDecay` gives AdamW |
| `AdamW`, `Adamax`, `NAdam`, `RAdam`, `RMSprop`, `Adagrad`, `Adadelta` | PyTorch's arguments and defaults in camel case (`betas` are `beta1`, `beta2`; `lr` is `rate`) |
| `Lion(parameters, rate, beta1, beta2, weightDecay)`, `LAMB(...)` | As their papers give them |
| `LBFGS(parameters, rate, maxIter, ...)` | `step { loss }` takes a closure that fills the gradients and gives the loss; no line search yet |
| `clipGradients(parameters, maxNorm)` | Clips by global norm |
| `cosineRate(step, steps, peak, warmup, floor)` | Cosine schedule with warm-up; assign it to the optimizer's `rate` each step |

`step()` updates the parameters in place and clears their gradients. Every optimizer gives its state with `stateTensors()` and takes it back with `restoreState`, so a run resumes with the same next step.

Rate schedules take the optimizer and set its `rate` at each `step()`, which also gives the new rate: `StepLR(opt, stepSize, gamma)`, `MultiStepLR(opt, milestones)`, `ExponentialLR`, `CosineAnnealingLR(opt, tMax, etaMin)`, `CosineAnnealingWarmRestarts(opt, t0, tMult)`, `LinearLR`, `ConstantLR`, `PolynomialLR`, `LambdaLR(opt) { epoch -> ... }`, `CyclicLR(opt, baseLr, maxLr)` and `OneCycleLR(opt, maxLr, totalSteps)` are `Schedule`s; `ReduceLROnPlateau(opt).step(metric)` lowers the rate when the metric stops improving.

## Checkpoints

`save(model, path)` and `load(model, path)` write and read safetensors files under PyTorch's parameter names (`0.weight`, `2.bias`, running statistics of `BatchNorm2d` included). `loadTensors` reads `F32`, `F16`, `BF16` and `F64` tensors as `f32`, and `saveTensors` writes a list of named tensors. `loadTorch(model, path)` reads a checkpoint saved by PyTorch, mapping names that do not line up one to one; see [From PyTorch and Python](from-pytorch-and-python.md).

## Multi-task models

`gradients` and `projectConflicts` give per-task gradients over shared layers and PCGrad surgery, for models trained on several tasks at once, as genta is.

## An example

The program of [Getting started](getting-started.md) trains two models with these parts.



---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
