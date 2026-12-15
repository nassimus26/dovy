# Parallel and distributed

Dovy-AI trains on every core of a machine and on the machines of a cluster, with the same result as training on the whole batch at once. Both work on the CPU today.

## Over the cores: dataParallel

`dataParallel` splits each batch over workers, one model replica each, and combines their gradients weighted by their rows, so the result equals training one model on the whole batch. Each worker builds its replica from the function you give, so build the model inside it rather than capturing one. The losses below are the same as one model on the whole batch, whether the batch is split over 4 workers or over more workers than it has rows:

```kotlin dovy
import ml.{Linear, ReLU, Sequential, Layer, mse, SGD, dataParallel}
import tensor.{tensor}

fun net(): any Layer = Sequential([Linear(3, 8, seed = 1), ReLU(), Linear(8, 1, seed = 2)])

fun main() {
    var xs = List<f32>()
    var ys = List<f32>()
    for i in 0..<64 {
        let a = f32(i % 7) / f32(7)
        let b = f32(i % 5) / f32(5)
        let c = f32(i % 3) / f32(3)
        xs.addAll([a, b, c])
        ys.add(a * f32(2) - b + c * c)
    }
    let x = tensor(xs, [64, 3])
    let y = tensor(ys, [64, 1])
    // One model on the whole batch.
    let single = net()
    let sgd = SGD(single.parameters(), rate = f32(0.1))
    var singleLosses = List<f32>()
    for step in 0..<20 {
        for p in single.parameters() {
            p.zeroGrad()
        }
        let l = mse(single.forward(x), y)
        single.backward(l.grad)
        sgd.step()
        singleLosses.add(l.value)
    }
    // The same training split over 4 workers.
    var parallelLosses = List<f32>()
    dataParallel({ -> net() }, { p, t -> mse(p, t) }, workers = 4) { dp ->
        let opt = SGD(dp.model.parameters(), rate = f32(0.1))
        for step in 0..<20 {
            for p in dp.model.parameters() {
                p.zeroGrad()
            }
            parallelLosses.add(dp.step(x, y))
            opt.step()
        }
    }
    var worst: f32 = f32(0)
    for i in 0..<20 {
        let raw = singleLosses[i] - parallelLosses[i]
        let d = if raw < f32(0) { -raw } else { raw }
        if d > worst {
            worst = d
        }
    }
    print("${singleLosses[0]} ${worst < f32(1e-5)}")
    // Three rows over eight workers: three workers get a row each.
    let few = x.slice(0, 0, 3).contiguous()
    let fewTargets = y.slice(0, 0, 3).contiguous()
    let one = net()
    let expected = mse(one.forward(few), fewTargets).value
    dataParallel({ -> net() }, { p, t -> mse(p, t) }, workers = 8) { dp ->
        let got = dp.step(few, fewTargets)
        let raw = got - expected
        let d = if raw < f32(0) { -raw } else { raw }
        print("${dp.workers} ${d < f32(1e-6)}")
    }
}
```

```text
2.513622 true
8 true
```

## Over a cluster: ml.distributed

`ml.distributed` runs the same data-parallel training across a cluster's machines, over Dovy's remote tasks (chapter 29 of the specification): `splitRows` and `shipRows` send each machine its share of a batch, `shipParameters` sends the model's weights, `workerStep` runs a step on a machine and returns its gradients, and `gather` combines them. The cluster's membership, failure detection and cancellation are the runtime's, so a machine that is lost cancels its step instead of hanging the others.

## Sharded tensors

A `ShardedTensor` or `PerDevice` value spreads a tensor over a cluster's devices; the collectives `allGather`, `reduceScatter`, `allReduce` and `broadcast` move data between them, and are differentiated as their transposes, so a model written with sharded parameters gets its gradients on the same devices ([Automatic differentiation](automatic-differentiation.md#across-devices)).

## Planned

> **Planned.** Collectives on GPUs through NCCL and the vendor libraries, launch graphs that replay a whole step with one call, and pipeline and tensor parallelism for models larger than one device ([GPU](gpu.md)).

The complete program on this page is also in the [AI and numerical computing guide](../../docs/13-ai-and-numbers.md), where the compiler's test suite runs it and checks its output.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
