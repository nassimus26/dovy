# From PyTorch and Python

Most models and most data work start in Python. Dovy-AI meets them in three ways: it reads PyTorch's checkpoints and keeps its names, it maps PyTorch's API to its own so code translates line by line, and it binds the Python data-science libraries with types.

## PyTorch checkpoints

Weights saved by PyTorch load into a Dovy model with `ml.loadTorch(model, "model.safetensors")`, which maps PyTorch's parameter names to the layers'. Names that do not line up one to one are mapped too: `nn.MultiheadAttention` packs query, key and value into one `in_proj_weight`, which `loadTorch` splits:

```kotlin dovy
import tensor.{Tensor, randn}
import ml.{MultiHeadAttention, saveTensors, loadTorch, fromTorch}
import fs

fun main() {
    let packed = randn<f32>([12, 4], seed = 1)
    let bias = randn<f32>([12], seed = 2)
    let out = randn<f32>([4, 4], seed = 3)
    let outBias = randn<f32>([4], seed = 4)
    let tensors: List<(String, Tensor<f32>)> = [
        ("in_proj_weight", packed),
        ("in_proj_bias", bias),
        ("out_proj.weight", out),
        ("out_proj.bias", outBias),
    ]
    let path = "torch_names_test.safetensors"
    saveTensors(tensors, path).ok() ?? fail("save")
    let attention = MultiHeadAttention(4, 2, seed = 9)
    match loadTorch(attention, path) {
        Ok(_) -> print("loaded")
        Err(e) -> print(e.message)
    }
    print(attention.key.weight.value.toList() == packed.slice(0, 4, 8).contiguous().toList())
    print(attention.value.bias.value.toList() == bias.slice(0, 8, 12).contiguous().toList())
    print(attention.output.weight.value.toList() == out.toList())
    let names = fromTorch(["layers.0.self_attn.in_proj_bias": bias]).keys.sorted()
    print(names)
    _ = fs.remove(path)
}
```

```text
loaded
true
true
true
[layers.0.self_attn.key.bias, layers.0.self_attn.query.bias, layers.0.self_attn.value.bias]
```

## The PyTorch-to-Dovy mapping

| PyTorch | Dovy |
|---|---|
| `torch.tensor`, `zeros`, `ones`, `arange`, `eye`, `randn`, `rand` | `tensor.tensor`, `zeros`, `ones`, `arange`, `eye`, `randn`, `uniform` (seeded) |
| `x @ y`, `x.T`, `x.transpose(a, b)`, `x.reshape`, `x.view`, `x[i]`, `x[idx]` | `x @ y`, `x.t`, `x.transposed(a, b)`, `x.reshaped`, `x.reshaped`, `x.row(i)`, `x.rows(idx)` |
| `x.sum(dim, keepdim)`, `mean`, `max`, `argmax`, `softmax` | `x.sum(axis, keep)`, `mean`, `max`, `argmax`, `softmax` |
| `numpy.load`, `numpy.save`, `np.memmap` rows | `loadNpy`, `saveNpy`, `openNpy(path).rows` |
| `nn.Linear`, `Embedding`, `LayerNorm`, `Dropout`, `Conv2d`, `BatchNorm2d`, `MaxPool2d`, `AvgPool2d`, `AdaptiveAvgPool2d(1)`, `Flatten`, `MultiheadAttention`, `ReLU`, `Tanh`, `GELU(approximate="tanh")`, `Sigmoid`, `Sequential` | `ml.Linear`, `Embedding`, `LayerNorm`, `Dropout`, `Conv2d`, `BatchNorm2d`, `MaxPool2d`, `AvgPool2d`, `GlobalAvgPool`, `Flatten`, `MultiHeadAttention`, `ReLU`, `Tanh`, `GELU`, `Sigmoid`, `Sequential` |
| `nn.LeakyReLU`, `PReLU`, `ELU`, `SELU`, `CELU`, `ReLU6`, `Hardtanh`, `Hardswish`, `Hardsigmoid`, `Mish`, `Softplus`, `Softsign`, `Tanhshrink`, `LogSigmoid`, `Softmax(dim)`, `LogSoftmax(dim)`, `Softmin(dim)`, `GLU(dim)`; `F.leaky_relu`, `F.log_softmax`, `F.glu`... | `ml.LeakyReLU`, `PReLU`, ... under the same names and arguments (`negative_slope` is `negativeSlope`); `ml.leakyRelu`, `logSoftmax`, `glu`...; a SwiGLU or GeGLU written with `chunk(2)` is `SwiGLU(dim)`, `GeGLU(dim)` |
| `F.l1_loss`, `smooth_l1_loss`, `nll_loss`, `kl_div`, `binary_cross_entropy_with_logits`, `ctc_loss`, `margin_ranking_loss`, `triplet_margin_loss`, ...; `reduction="sum"` | `ml.l1`, `smoothL1`, `nll`, `kl`, `binaryCrossEntropyWithLogits`, `ctc`, `marginRanking`, `tripletMargin`, ... returning a `Loss` (or a `MultiLoss` for several inputs) with the gradients; `reduction = Reduction.Sum`; `ctc` takes a list of label lists in place of padded targets and their lengths |
| `optim.AdamW(model.parameters(), lr=1e-3, betas=(0.9, 0.999))`, `RMSprop`, `NAdam`, ...; `lr_scheduler.StepLR(opt, 30)`, `OneCycleLR`, ... | `AdamW(model.parameters(), rate = f32(0.001), beta1 = f32(0.9), beta2 = f32(0.999))`, `RMSprop`, `NAdam`, ...; `StepLR(opt, 30)`, `OneCycleLR`, ...; `optimizer.state_dict()` is `stateTensors()`; `LBFGS.step(closure)` takes a closure that fills the gradients |
| `nn.BatchNorm1d(64)`, `BatchNorm3d`, `InstanceNorm2d(c, affine=True)`, `RMSNorm(d)`, `LocalResponseNorm(5)` | The same names and arguments (`track_running_stats` is `trackRunningStats`); checkpoints load under `weight`, `bias`, `running_mean`, `running_var` |
| `F.normalize(x, dim=1)`, `F.cosine_similarity(a, b)`, `F.pairwise_distance(a, b)`, `F.gumbel_softmax(l, tau, hard=True)`, `F.affine_grid(theta, size)`, `F.grid_sample(x, grid, padding_mode="border")`, `F.dropout2d(x, 0.2)`, `torch.func.functional_call(model, params, x)` | `let (y, back) = normalize(x, dim = 1)`, `cosineSimilarity(a, b)`, `pairwiseDistance(a, b)`, `gumbelSoftmax(l, tau = tau, hard = true)`, `affineGrid(theta, size)`, `gridSample(x, grid, padding = GridPadding.Border)`, `dropout2d(x, p = 0.2)`, `functionalCall(model, params, x)`; `back(grad)` gives the input gradients |
| `torch.quantize_per_channel(w, s, z, 0, torch.qint8)`, `torch.fake_quantize_per_tensor_affine`, `FakeQuantize`, `nn.qat.Linear`, `x.to(torch.float8_e4m3fn)`, `torch._scaled_mm`, a GPTQ or AWQ `qweight` | `quantizePerChannel(w, axis = 0)` (parameters chosen as the min-max observer chooses them), `fakeQuantize(x, scale, zero, qmin, qmax)`, `FakeQuantize(Observer.MinMax)`, `QATLinear`, `toFloat8(x, Float8.E4M3)`, `float8Product(a, b, scaleA = sa, scaleB = sb)`, `unpackInt4(qweight, qzeros, scales, inputs, outputs, groupSize, Int4Packing.Awq)` |
| `nn.ModuleList`, `nn.ModuleDict`, `p.requires_grad_(False)`, `register_forward_hook`, `AveragedModel(model, multi_avg_fn=get_ema_multi_avg_fn(0.999))`, `SWALR`, `prune.l1_unstructured(m, "weight", 0.3)` | `ModuleList`, `ModuleDict`, `freeze(layer)` (and `trainable(model)` for the optimizer), `Hooked(layer, after = { x, y -> ... })`, `AveragedModel(model.parameters(), decay = f32(0.999))`, `SWALR`, `l1Unstructured(m.weight, 0.3)`; an amount up to 1 is a share, above it a count |
| `nn.EmbeddingBag(n, d, mode="max", padding_idx=0)`, `bag(ids, offsets, per_sample_weights=w)`, `nn.Embedding(n, d, max_norm=1.0, sparse=True)` with `optim.SparseAdam`, `F.one_hot(x, 5)` | `EmbeddingBag(n, d, mode = BagMode.Max, padding = 0)`, `bag.bag(ids, offsets, w)`, `Embedding(n, d, maxNorm = f32(1), sparse = true)` with `SparseAdam([emb])`, `oneHot(x, 5)` (in `f32`) |
| `nn.LSTM(2, 3, 2, batch_first=True, bidirectional=True)`, `pack_padded_sequence(x, lengths, batch_first=True, enforce_sorted=False)`, `pad_packed_sequence`, `nn.RNN(nonlinearity="relu")` | `LSTM(2, 3, layers = 2, bidirectional = true)`, `lstm.runPacked(packPadded(x, lengths))`, `padPacked`, `RNN(nonlinearity = Nonlinearity.Relu)`; a `PackedSequence` keeps the padded batch and the lengths, not PyTorch's time-major data |
| `F.scaled_dot_product_attention(q, k, v, attn_mask=m, is_causal=True, enable_gqa=True)`, a LLaMA attention with rotary positions and a KV cache | `scaledDotProductAttention(q, k, v, mask = m, causal = true)` (grouped-query when `k` has fewer heads), `GroupedQueryAttention(size, heads, kvHeads, rotary = true)` with `step(x, cache)` and a `KVCache`; a boolean mask becomes an additive one (0 or `MASKED`) |
| `nn.MaxPool2d(3, 2, 1, ceil_mode=True, return_indices=True)`, `AdaptiveMaxPool2d((2, 3))`, `nn.Upsample(scale_factor=2, mode="bilinear", align_corners=True)`, `F.interpolate`, `F.pad(x, (1, 1), mode="reflect")` | `MaxPool2d(3, stride = 2, padding = 1, ceilMode = true)` then `pool.indices`, `AdaptiveMaxPool2d([2, 3])`, `Upsample(scaleFactor = f32(2), mode = Interpolation.Bilinear, alignCorners = true)`, `interpolate`, `pad(x, [1, 1], PaddingMode.Reflect)` |
| `nn.Conv2d(c, c, 3, padding="same", groups=c, bias=False, padding_mode="reflect")`, `Conv3d`, `ConvTranspose1d(..., output_padding=1)`, `nn.Unfold` | `Conv2d(c, c, 3, padding = SAME, groups = c, useBias = false, paddingMode = PaddingMode.Reflect)`, `Conv3d`, `ConvTranspose1d(..., outputPadding = 1)`, `Unfold`; kernels, strides and paddings are one `Int` for every dimension |
| `F.mse_loss`, `F.cross_entropy`, `F.binary_cross_entropy_with_logits` | `ml.mse`, `crossEntropy`, `binaryCrossEntropy` |
| `optim.SGD(momentum)`, `Adam`, `AdamW`, `clip_grad_norm_`, `CosineAnnealingLR` with warm-up | `ml.SGD`, `Adam`, `Adam(weightDecay = ...)`, `clipGradients`, `cosineRate` |
| `loss.backward()`, `opt.step()`, `opt.zero_grad()` | `model.backward(loss.grad)`, `opt.step()` (which clears the gradients) |
| `model.train()`, `model.eval()`, `state_dict` | `model.train(true)`, `model.train(false)`, `save` and `load` |
| `DataLoader(shuffle=True)`, `GradScaler`, `torch.autocast(dtype=torch.bfloat16)` | `Batches.each(prefetch)` or `FileBatches`, `LossScaler`, `model.autocast(Precision.Bf16)` |

## Migrating Python code

`dovy migrate --from python` translates a Python program into Dovy, unit by unit in dependency order, with a language model of your choice. Each unit is checked by compiling it, by tests recorded from the original's running calls (`dovy migrate profile --from python --tests`), and by the original's own output; a unit that fails is translated again with its failure. `compat.py` gives Python's exact semantics where they differ from Dovy's (truthiness, floor division and modulo, rounding, slices, float printing, `super()`), checked against CPython. See [Dovy for Python developers](../../docs/05-dovy-for-python-developers.md).

## Python libraries, typed

When a library exists only in Python, Dovy calls it with a pinned interpreter, and the most used ones are bound with types so the compiler checks each call: NumPy (`python.numpy`, with Dovy tensors lent without a copy), pandas, Polars, matplotlib, SciPy, ONNX and ONNX Runtime, OpenCV, XGBoost, LightGBM and, in part, Hugging Face. A [Jupyter kernel](../../tutorials/17-notebooks.md) runs Dovy notebooks. See [Data science libraries](../../docs/23-data-science-libraries.md).

## Planned

scikit-learn code moves to the native `learn` package, with the same estimators and parameters ([Classical machine learning](classical-machine-learning.md)).

> **Planned.** A typed `python.sklearn` binding for what `learn` does not cover.

The complete program on this page is also in the [AI and numerical computing guide](../../docs/13-ai-and-numbers.md), where the compiler's test suite runs it and checks its output.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
