# Parallel and distributed

Dovy-AI trains on every core of a machine and on the machines of a cluster, with the same result as training on the whole batch at once. Both work on the CPU today.

## Inside one step

Without any code of yours, one training step already uses every core: large matrix products are split by rows or columns, many small ones (attention's, one per example and head) are handed out whole, and `exp`, `tanh` and `gelu` of a large tensor and its slope are split in parts. Every element is computed the same way whatever the number of cores, so the losses do not depend on it (`DOVY_THREADS=1` gives the same numbers). Each part is a task, and idle cores stay awake for a millisecond after a task starts so that the next step's tasks start at once ([spec 11.1](../../spec/11-concurrency.md)).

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

### Training on a cluster's nodes: ml.cluster.DataParallel

`ml.cluster.DataParallel` is the trainer built on these pieces, for running in production. Each step splits the batch's rows over the live nodes, runs every share at once, and combines the gradients weighted by rows, so the step is the one a single model takes on the whole batch. When a node is lost during a step, its rows run again on the nodes that are left. A node that joins the cluster takes a share from the next step on. `save` writes the run's parameters, buffers, optimizer state and step count to one safetensors file, written beside its path and renamed over it, so a crash leaves the previous checkpoint whole. `resume` takes the run back on any number of nodes, and its next step is the one the saved run would have taken.

```kotlin dovy
import ml.{Layer, Loss, Sequential, Linear, Tanh, Adam, mse, WorkerResult}
import ml.cluster.{DataParallel, Job, runJob}

fun makeNet(): any Layer = Sequential([Linear(3, 8, seed = 1), Tanh(), Linear(8, 1, seed = 2)])
fun lossOf(p: Tensor<f32>, t: Tensor<f32>): Loss = mse(p, t)

let net = makeNet()
let trainer = DataParallel(here, net, Adam(net.parameters(), rate = f32(0.05)), label = "trainer")
for step in 0..<1000 {
    let loss = trainer.step(x, y) { node, job -> here.run(node) { runJob(makeNet(), job, lossOf) } }?
    if step % 100 == 99 {
        trainer.save("checkpoints/run.safetensors")?
    }
}
```

You write the remote block yourself, so that the model and the loss are compiled into every node. Each node builds the model with the same shape and takes the step's parameter values from the job. The types the block captures and returns (`Job`, `WorkerResult`) must be imported in its file. A worker failure that is not a lost or unreachable node, such as a bug in the block or builds that disagree, stops the step with a `TrainError`, and the model and optimizer are left as they were. `run/ml_data_parallel.dovy` trains on a simulated cluster of four nodes. One node crashes and later comes back, the run is checkpointed and resumed by a new trainer, and every loss matches one model trained on the whole batch.

## Sharded tensors

A `ShardedTensor` or `PerDevice` value spreads a tensor over a cluster's devices; the collectives `allGather`, `reduceScatter`, `allReduce` and `broadcast` move data between them, and are differentiated as their transposes, so a model written with sharded parameters gets its gradients on the same devices ([Automatic differentiation](automatic-differentiation.md#across-devices)).

## Planned

> **Planned.** Collectives between the GPUs of several machines through NCCL and RCCL, launch graphs that replay a whole step with one call, and pipeline and tensor parallelism for models larger than one device ([GPU](gpu.md)).

The complete program on this page is also in the [AI and numerical computing guide](../../docs/13-ai-and-numbers.md), where the compiler's test suite runs it and checks its output.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
