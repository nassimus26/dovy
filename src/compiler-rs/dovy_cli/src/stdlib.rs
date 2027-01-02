// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The standard library's packages (chapter 17.2), written in Dovy under
//! `src/std/` and compiled into `dovy`.
//!
//! A program gets the packages it imports, and those they import, as a
//! project of their own whose packages are named `std.<module>`. Every
//! project reaches them by the module's name, `import time.{Date}`, unless
//! it has a package or a dependency of that name, which comes first.

use std::collections::BTreeSet;
use std::path::PathBuf;

use dovy_hir::native;

use crate::project::{File, Unit};

/// Every file of the standard library: its package under `std`, and its
/// path under `src/std/`.
const FILES: &[(&str, &str, &str)] = &[
    ("collections", "collections/bitset.dovy", include_str!("../../../std/collections/bitset.dovy")),
    ("collections", "collections/caches.dovy", include_str!("../../../std/collections/caches.dovy")),
    ("collections", "collections/deque.dovy", include_str!("../../../std/collections/deque.dovy")),
    ("collections", "collections/keys.dovy", include_str!("../../../std/collections/keys.dovy")),
    ("collections", "collections/linked.dovy", include_str!("../../../std/collections/linked.dovy")),
    ("collections", "collections/pool.dovy", include_str!("../../../std/collections/pool.dovy")),
    ("collections", "collections/multi.dovy", include_str!("../../../std/collections/multi.dovy")),
    ("collections", "collections/persistent.dovy", include_str!("../../../std/collections/persistent.dovy")),
    ("collections", "collections/priority.dovy", include_str!("../../../std/collections/priority.dovy")),
    ("collections", "collections/ranges.dovy", include_str!("../../../std/collections/ranges.dovy")),
    ("collections", "collections/recency.dovy", include_str!("../../../std/collections/recency.dovy")),
    ("collections", "collections/sketches.dovy", include_str!("../../../std/collections/sketches.dovy")),
    ("collections", "collections/small.dovy", include_str!("../../../std/collections/small.dovy")),
    ("collections", "collections/sorted.dovy", include_str!("../../../std/collections/sorted.dovy")),
    ("collections", "collections/trie.dovy", include_str!("../../../std/collections/trie.dovy")),
    ("crypto", "crypto/crypto.dovy", include_str!("../../../std/crypto/crypto.dovy")),
    ("crypto.algorithms", "crypto/algorithms.dovy", include_str!("../../../std/crypto/algorithms.dovy")),
    ("crypto.x509", "crypto/x509.dovy", include_str!("../../../std/crypto/x509.dovy")),
    ("crypto.keystore", "crypto/keystore.dovy", include_str!("../../../std/crypto/keystore.dovy")),
    ("crypto.legacy", "crypto/legacy.dovy", include_str!("../../../std/crypto/legacy.dovy")),
    ("crypto.bcrypt", "crypto/bcrypt.dovy", include_str!("../../../std/crypto/bcrypt.dovy")),
    ("crypto.records", "crypto/records.dovy", include_str!("../../../std/crypto/records.dovy")),
    ("crypto.compat.hashlib", "crypto/compat/hashlib.dovy", include_str!("../../../std/crypto/compat/hashlib.dovy")),
    ("crypto.compat.hmac", "crypto/compat/hmac.dovy", include_str!("../../../std/crypto/compat/hmac.dovy")),
    ("crypto.compat.secrets", "crypto/compat/secrets.dovy", include_str!("../../../std/crypto/compat/secrets.dovy")),
    ("compat.py", "compat/py.dovy", include_str!("../../../std/compat/py.dovy")),
    ("compat.py", "compat/pyobject.dovy", include_str!("../../../std/compat/pyobject.dovy")),
    ("compat.py", "compat/pyformat.dovy", include_str!("../../../std/compat/pyformat.dovy")),
    ("compat.py", "compat/pylist.dovy", include_str!("../../../std/compat/pylist.dovy")),
    ("compat.py", "compat/pybig.dovy", include_str!("../../../std/compat/pybig.dovy")),
    ("compat.py", "compat/pystr.dovy", include_str!("../../../std/compat/pystr.dovy")),
    ("cluster.consensus", "cluster/consensus/raft.dovy", include_str!("../../../std/cluster/consensus/raft.dovy")),
    ("cluster.consensus", "cluster/consensus/host.dovy", include_str!("../../../std/cluster/consensus/host.dovy")),
    (
        "cluster.consensus",
        "cluster/consensus/filelog.dovy",
        include_str!("../../../std/cluster/consensus/filelog.dovy"),
    ),
    (
        "cluster.consensus",
        "cluster/consensus/sharedlog.dovy",
        include_str!("../../../std/cluster/consensus/sharedlog.dovy"),
    ),
    (
        "cluster.consensus",
        "cluster/consensus/service.dovy",
        include_str!("../../../std/cluster/consensus/service.dovy"),
    ),
    ("cluster.consensus", "cluster/consensus/wire.dovy", include_str!("../../../std/cluster/consensus/wire.dovy")),
    ("cluster.consensus", "cluster/consensus/clock.dovy", include_str!("../../../std/cluster/consensus/clock.dovy")),
    (
        "cluster.consensus",
        "cluster/consensus/replicated.dovy",
        include_str!("../../../std/cluster/consensus/replicated.dovy"),
    ),
    ("cluster.consensus", "cluster/consensus/lease.dovy", include_str!("../../../std/cluster/consensus/lease.dovy")),
    ("cluster.consensus", "cluster/consensus/shards.dovy", include_str!("../../../std/cluster/consensus/shards.dovy")),
    ("cluster.consensus", "cluster/consensus/fence.dovy", include_str!("../../../std/cluster/consensus/fence.dovy")),
    ("encoding.der", "encoding/der.dovy", include_str!("../../../std/encoding/der.dovy")),
    ("config", "config/config.dovy", include_str!("../../../std/config/config.dovy")),
    ("csv", "csv/csv.dovy", include_str!("../../../std/csv/csv.dovy")),
    ("archive", "archive/tar.dovy", include_str!("../../../std/archive/tar.dovy")),
    ("compress", "compress/deflate.dovy", include_str!("../../../std/compress/deflate.dovy")),
    ("compress", "compress/inflate.dovy", include_str!("../../../std/compress/inflate.dovy")),
    ("compress", "compress/fast.dovy", include_str!("../../../std/compress/fast.dovy")),
    ("compress", "compress/huffman.dovy", include_str!("../../../std/compress/huffman.dovy")),
    ("compress", "compress/pack.dovy", include_str!("../../../std/compress/pack.dovy")),
    ("compress", "compress/plan.dovy", include_str!("../../../std/compress/plan.dovy")),
    ("compress", "compress/sums.dovy", include_str!("../../../std/compress/sums.dovy")),
    ("compress", "compress/zstd.dovy", include_str!("../../../std/compress/zstd.dovy")),
    ("compress", "compress/unzstd.dovy", include_str!("../../../std/compress/unzstd.dovy")),
    ("compress", "compress/xxhash.dovy", include_str!("../../../std/compress/xxhash.dovy")),
    ("compress.brotli", "compress/brotli/brotli.dovy", include_str!("../../../std/compress/brotli/brotli.dovy")),
    ("compress.brotli", "compress/brotli/encode.dovy", include_str!("../../../std/compress/brotli/encode.dovy")),
    ("compress.brotli", "compress/brotli/tables.dovy", include_str!("../../../std/compress/brotli/tables.dovy")),
    ("compress.zip", "compress/zip/zip.dovy", include_str!("../../../std/compress/zip/zip.dovy")),
    ("image", "image/image.dovy", include_str!("../../../std/image/image.dovy")),
    ("image", "image/png.dovy", include_str!("../../../std/image/png.dovy")),
    ("image", "image/jpeg.dovy", include_str!("../../../std/image/jpeg.dovy")),
    ("image", "image/resize.dovy", include_str!("../../../std/image/resize.dovy")),
    ("avro", "avro/avro.dovy", include_str!("../../../std/avro/avro.dovy")),
    ("avro", "avro/typed.dovy", include_str!("../../../std/avro/typed.dovy")),
    ("avro.registry", "avro/registry.dovy", include_str!("../../../std/avro/registry.dovy")),
    ("audio", "audio/audio.dovy", include_str!("../../../std/audio/audio.dovy")),
    ("audio", "audio/wav.dovy", include_str!("../../../std/audio/wav.dovy")),
    ("audio", "audio/flac.dovy", include_str!("../../../std/audio/flac.dovy")),
    ("audio", "audio/resample.dovy", include_str!("../../../std/audio/resample.dovy")),
    ("audio", "audio/stft.dovy", include_str!("../../../std/audio/stft.dovy")),
    ("video", "video/video.dovy", include_str!("../../../std/video/video.dovy")),
    ("fs", "fs/fs.dovy", include_str!("../../../std/fs/fs.dovy")),
    ("fs", "fs/assertions.dovy", include_str!("../../../std/fs/assertions.dovy")),
    ("fs", "fs/disk.dovy", include_str!("../../../std/fs/disk.dovy")),
    ("fs", "fs/path.dovy", include_str!("../../../std/fs/path.dovy")),
    ("http", "http/client.dovy", include_str!("../../../std/http/client.dovy")),
    ("http", "http/proxy.dovy", include_str!("../../../std/http/proxy.dovy")),
    ("http", "http/events.dovy", include_str!("../../../std/http/events.dovy")),
    ("http", "http/streams.dovy", include_str!("../../../std/http/streams.dovy")),
    ("http", "http/pool.dovy", include_str!("../../../std/http/pool.dovy")),
    ("http", "http/h2.dovy", include_str!("../../../std/http/h2.dovy")),
    ("http", "http/h3.dovy", include_str!("../../../std/http/h3.dovy")),
    ("http", "http/hpack.dovy", include_str!("../../../std/http/hpack.dovy")),
    ("http", "http/message.dovy", include_str!("../../../std/http/message.dovy")),
    ("http", "http/server.dovy", include_str!("../../../std/http/server.dovy")),
    ("http", "http/stub.dovy", include_str!("../../../std/http/stub.dovy")),
    ("http", "http/websocket.dovy", include_str!("../../../std/http/websocket.dovy")),
    ("http.compat.httpx", "http/compat/httpx.dovy", include_str!("../../../std/http/compat/httpx.dovy")),
    ("http.compat.requests", "http/compat/requests.dovy", include_str!("../../../std/http/compat/requests.dovy")),
    ("json", "json/json.dovy", include_str!("../../../std/json/json.dovy")),
    ("json", "json/broken.dovy", include_str!("../../../std/json/broken.dovy")),
    ("json", "json/patch.dovy", include_str!("../../../std/json/patch.dovy")),
    ("json", "json/assertions.dovy", include_str!("../../../std/json/assertions.dovy")),
    ("json", "json/schema.dovy", include_str!("../../../std/json/schema.dovy")),
    ("i18n", "i18n/locale.dovy", include_str!("../../../std/i18n/locale.dovy")),
    ("i18n", "i18n/messages.dovy", include_str!("../../../std/i18n/messages.dovy")),
    ("memory", "memory/budget.dovy", include_str!("../../../std/memory/budget.dovy")),
    ("memory", "memory/size.dovy", include_str!("../../../std/memory/size.dovy")),
    ("runtime", "runtime/runtime.dovy", include_str!("../../../std/runtime/runtime.dovy")),
    ("perf", "perf/assertions.dovy", include_str!("../../../std/perf/assertions.dovy")),
    ("perf", "perf/perf.dovy", include_str!("../../../std/perf/perf.dovy")),
    ("net.dns", "net/dns.dovy", include_str!("../../../std/net/dns.dovy")),
    ("net", "net/net.dovy", include_str!("../../../std/net/net.dovy")),
    ("objectstore", "objectstore/objectstore.dovy", include_str!("../../../std/objectstore/objectstore.dovy")),
    ("uuid", "uuid/uuid.dovy", include_str!("../../../std/uuid/uuid.dovy")),
    ("board", "board/board.dovy", include_str!("../../../std/board/board.dovy")),
    ("cli", "cli/cli.dovy", include_str!("../../../std/cli/cli.dovy")),
    ("mail", "mail/mail.dovy", include_str!("../../../std/mail/mail.dovy")),
    ("term", "term/term.dovy", include_str!("../../../std/term/term.dovy")),
    ("jupyter", "jupyter/jupyter.dovy", include_str!("../../../std/jupyter/jupyter.dovy")),
    ("jupyter.live", "jupyter/live.dovy", include_str!("../../../std/jupyter/live.dovy")),
    ("gpu", "gpu/gpu.dovy", include_str!("../../../std/gpu/gpu.dovy")),
    ("gpu", "gpu/ops.dovy", include_str!("../../../std/gpu/ops.dovy")),
    ("gpu", "gpu/kernels.dovy", include_str!("../../../std/gpu/kernels.dovy")),
    ("gpu", "gpu/vulkan.dovy", include_str!("../../../std/gpu/vulkan.dovy")),
    ("gpu", "gpu/modules.dovy", include_str!("../../../std/gpu/modules.dovy")),
    ("gpu", "gpu/variants.dovy", include_str!("../../../std/gpu/variants.dovy")),
    ("gpu", "gpu/metal.dovy", include_str!("../../../std/gpu/metal.dovy")),
    ("gpu", "gpu/blas.dovy", include_str!("../../../std/gpu/blas.dovy")),
    ("gpu", "gpu/collective.dovy", include_str!("../../../std/gpu/collective.dovy")),
    ("gpu.cuda", "gpu/own/cuda.dovy", include_str!("../../../std/gpu/own/cuda.dovy")),
    ("gpu.rocm", "gpu/own/rocm.dovy", include_str!("../../../std/gpu/own/rocm.dovy")),
    ("gpu.metal", "gpu/own/metal.dovy", include_str!("../../../std/gpu/own/metal.dovy")),
    ("gpu.vulkan", "gpu/own/vulkan.dovy", include_str!("../../../std/gpu/own/vulkan.dovy")),
    ("gpu.webgpu", "gpu/own/webgpu.dovy", include_str!("../../../std/gpu/own/webgpu.dovy")),
    ("gpu.tensor", "gpu/tensor/tensor.dovy", include_str!("../../../std/gpu/tensor/tensor.dovy")),
    ("gpu.tensor", "gpu/tensor/kernels.dovy", include_str!("../../../std/gpu/tensor/kernels.dovy")),
    ("gpu.tensor", "gpu/tensor/conv.dovy", include_str!("../../../std/gpu/tensor/conv.dovy")),
    ("gpu.tensor", "gpu/tensor/update.dovy", include_str!("../../../std/gpu/tensor/update.dovy")),
    ("gpu.tensor", "gpu/tensor/metal.dovy", include_str!("../../../std/gpu/tensor/metal.dovy")),
    ("gpu.tensor", "gpu/tensor/recurrent.dovy", include_str!("../../../std/gpu/tensor/recurrent.dovy")),
    ("gpu.tensor", "gpu/tensor/norms.dovy", include_str!("../../../std/gpu/tensor/norms.dovy")),
    ("gpu.tensor", "gpu/tensor/curves.dovy", include_str!("../../../std/gpu/tensor/curves.dovy")),
    ("gpu.tensor", "gpu/tensor/planes.dovy", include_str!("../../../std/gpu/tensor/planes.dovy")),
    ("gpu.tensor", "gpu/tensor/coreconv.dovy", include_str!("../../../std/gpu/tensor/coreconv.dovy")),
    ("gpu.tensor", "gpu/tensor/windows.dovy", include_str!("../../../std/gpu/tensor/windows.dovy")),
    ("gpu.tensor", "gpu/tensor/volume.dovy", include_str!("../../../std/gpu/tensor/volume.dovy")),
    ("gpu.tensor", "gpu/tensor/rows.dovy", include_str!("../../../std/gpu/tensor/rows.dovy")),
    ("gpu.tensor", "gpu/tensor/tape.dovy", include_str!("../../../std/gpu/tensor/tape.dovy")),
    ("gpu.tensor", "gpu/tensor/cells.dovy", include_str!("../../../std/gpu/tensor/cells.dovy")),
    ("gpu.tensor", "gpu/tensor/heads.dovy", include_str!("../../../std/gpu/tensor/heads.dovy")),
    ("gpu.tensor", "gpu/tensor/kept.dovy", include_str!("../../../std/gpu/tensor/kept.dovy")),
    ("parquet", "parquet/parquet.dovy", include_str!("../../../std/parquet/parquet.dovy")),
    ("parquet", "parquet/snappy.dovy", include_str!("../../../std/parquet/snappy.dovy")),
    ("parquet", "parquet/nested.dovy", include_str!("../../../std/parquet/nested.dovy")),
    ("parquet", "parquet/write.dovy", include_str!("../../../std/parquet/write.dovy")),
    ("math", "math/bigint.dovy", include_str!("../../../std/math/bigint.dovy")),
    ("math", "math/constants.dovy", include_str!("../../../std/math/constants.dovy")),
    ("math", "math/decimal.dovy", include_str!("../../../std/math/decimal.dovy")),
    ("math", "math/dtw.dovy", include_str!("../../../std/math/dtw.dovy")),
    ("math", "math/random.dovy", include_str!("../../../std/math/random.dovy")),
    ("math.diff", "math/diff.dovy", include_str!("../../../std/math/diff.dovy")),
    ("cache", "cache/cache.dovy", include_str!("../../../std/cache/cache.dovy")),
    ("script", "script/value.dovy", include_str!("../../../std/script/value.dovy")),
    ("script", "script/syntax.dovy", include_str!("../../../std/script/syntax.dovy")),
    ("script", "script/interp.dovy", include_str!("../../../std/script/interp.dovy")),
    ("script", "script/vm.dovy", include_str!("../../../std/script/vm.dovy")),
    ("script", "script/builtins.dovy", include_str!("../../../std/script/builtins.dovy")),
    ("script", "script/check.dovy", include_str!("../../../std/script/check.dovy")),
    ("script", "script/complete.dovy", include_str!("../../../std/script/complete.dovy")),
    ("script", "script/host.dovy", include_str!("../../../std/script/host.dovy")),
    ("script", "script/full.dovy", include_str!("../../../std/script/full.dovy")),
    ("script", "script/fast.dovy", include_str!("../../../std/script/fast.dovy")),
    ("script", "script/net.dovy", include_str!("../../../std/script/net.dovy")),
    ("script", "script/typed.dovy", include_str!("../../../std/script/typed.dovy")),
    ("events", "events/events.dovy", include_str!("../../../std/events/events.dovy")),
    ("fencing", "fencing/fencing.dovy", include_str!("../../../std/fencing/fencing.dovy")),
    ("log", "log/log.dovy", include_str!("../../../std/log/log.dovy")),
    ("os", "os/os.dovy", include_str!("../../../std/os/os.dovy")),
    ("os", "os/process.dovy", include_str!("../../../std/os/process.dovy")),
    ("os", "os/shutdown.dovy", include_str!("../../../std/os/shutdown.dovy")),
    ("os", "os/signals.dovy", include_str!("../../../std/os/signals.dovy")),
    ("metrics", "metrics/metrics.dovy", include_str!("../../../std/metrics/metrics.dovy")),
    ("metrics", "metrics/formats.dovy", include_str!("../../../std/metrics/formats.dovy")),
    ("metrics.push", "metrics/push/push.dovy", include_str!("../../../std/metrics/push/push.dovy")),
    ("otel", "otel/otel.dovy", include_str!("../../../std/otel/otel.dovy")),
    ("otel", "otel/profiles.dovy", include_str!("../../../std/otel/profiles.dovy")),
    ("trace", "trace/trace.dovy", include_str!("../../../std/trace/trace.dovy")),
    ("data", "data/data.dovy", include_str!("../../../std/data/data.dovy")),
    ("ml", "ml/ml.dovy", include_str!("../../../std/ml/ml.dovy")),
    ("ml", "ml/conv.dovy", include_str!("../../../std/ml/conv.dovy")),
    ("ml", "ml/attention.dovy", include_str!("../../../std/ml/attention.dovy")),
    ("ml", "ml/recurrent.dovy", include_str!("../../../std/ml/recurrent.dovy")),
    ("ml", "ml/activations.dovy", include_str!("../../../std/ml/activations.dovy")),
    ("ml", "ml/losses.dovy", include_str!("../../../std/ml/losses.dovy")),
    ("ml", "ml/optim.dovy", include_str!("../../../std/ml/optim.dovy")),
    ("ml", "ml/norms.dovy", include_str!("../../../std/ml/norms.dovy")),
    ("ml", "ml/convnd.dovy", include_str!("../../../std/ml/convnd.dovy")),
    ("ml", "ml/layers.dovy", include_str!("../../../std/ml/layers.dovy")),
    ("ml", "ml/parallel.dovy", include_str!("../../../std/ml/parallel.dovy")),
    ("ml", "ml/distributed.dovy", include_str!("../../../std/ml/distributed.dovy")),
    ("ml.cluster", "ml/cluster/trainer.dovy", include_str!("../../../std/ml/cluster/trainer.dovy")),
    ("ml.cluster", "ml/cluster/syncbn.dovy", include_str!("../../../std/ml/cluster/syncbn.dovy")),
    ("ml.cluster", "ml/cluster/model_parallel.dovy", include_str!("../../../std/ml/cluster/model_parallel.dovy")),
    ("ml.cluster", "ml/cluster/zero.dovy", include_str!("../../../std/ml/cluster/zero.dovy")),
    ("ml.device", "ml/device/device.dovy", include_str!("../../../std/ml/device/device.dovy")),
    ("ml.device", "ml/device/layers.dovy", include_str!("../../../std/ml/device/layers.dovy")),
    ("ml.device", "ml/device/optim.dovy", include_str!("../../../std/ml/device/optim.dovy")),
    ("ml.device", "ml/device/replicas.dovy", include_str!("../../../std/ml/device/replicas.dovy")),
    ("ml", "ml/functional.dovy", include_str!("../../../std/ml/functional.dovy")),
    ("ml", "ml/pooling.dovy", include_str!("../../../std/ml/pooling.dovy")),
    ("ml", "ml/sdpa.dovy", include_str!("../../../std/ml/sdpa.dovy")),
    ("ml", "ml/rnn.dovy", include_str!("../../../std/ml/rnn.dovy")),
    ("ml", "ml/embeddings.dovy", include_str!("../../../std/ml/embeddings.dovy")),
    ("ml", "ml/tools.dovy", include_str!("../../../std/ml/tools.dovy")),
    ("ml", "ml/quant.dovy", include_str!("../../../std/ml/quant.dovy")),
    ("ml", "ml/plans.dovy", include_str!("../../../std/ml/plans.dovy")),
    ("ml", "ml/functions.dovy", include_str!("../../../std/ml/functions.dovy")),
    ("learn", "learn/learn.dovy", include_str!("../../../std/learn/learn.dovy")),
    ("learn", "learn/linalg.dovy", include_str!("../../../std/learn/linalg.dovy")),
    ("learn", "learn/metrics.dovy", include_str!("../../../std/learn/metrics.dovy")),
    ("learn", "learn/preprocess.dovy", include_str!("../../../std/learn/preprocess.dovy")),
    ("learn", "learn/linear.dovy", include_str!("../../../std/learn/linear.dovy")),
    ("learn", "learn/tree.dovy", include_str!("../../../std/learn/tree.dovy")),
    ("learn", "learn/cluster.dovy", include_str!("../../../std/learn/cluster.dovy")),
    ("learn", "learn/select.dovy", include_str!("../../../std/learn/select.dovy")),
    ("learn", "learn/svm.dovy", include_str!("../../../std/learn/svm.dovy")),
    ("learn", "learn/neighbors.dovy", include_str!("../../../std/learn/neighbors.dovy")),
    ("learn", "learn/bayes.dovy", include_str!("../../../std/learn/bayes.dovy")),
    ("learn", "learn/pairwise.dovy", include_str!("../../../std/learn/pairwise.dovy")),
    ("learn", "learn/boost.dovy", include_str!("../../../std/learn/boost.dovy")),
    ("learn", "learn/combine.dovy", include_str!("../../../std/learn/combine.dovy")),
    ("learn", "learn/density.dovy", include_str!("../../../std/learn/density.dovy")),
    ("learn", "learn/mixture.dovy", include_str!("../../../std/learn/mixture.dovy")),
    ("learn", "learn/decompose.dovy", include_str!("../../../std/learn/decompose.dovy")),
    ("learn", "learn/special.dovy", include_str!("../../../std/learn/special.dovy")),
    ("learn", "learn/impute.dovy", include_str!("../../../std/learn/impute.dovy")),
    ("learn", "learn/features.dovy", include_str!("../../../std/learn/features.dovy")),
    ("learn", "learn/sparse.dovy", include_str!("../../../std/learn/sparse.dovy")),
    ("learn", "learn/words.dovy", include_str!("../../../std/learn/words.dovy")),
    ("learn", "learn/sgd.dovy", include_str!("../../../std/learn/sgd.dovy")),
    ("learn", "learn/general.dovy", include_str!("../../../std/learn/general.dovy")),
    ("learn", "learn/discriminant.dovy", include_str!("../../../std/learn/discriminant.dovy")),
    ("learn", "learn/network.dovy", include_str!("../../../std/learn/network.dovy")),
    ("learn", "learn/manifold.dovy", include_str!("../../../std/learn/manifold.dovy")),
    ("learn", "learn/datasets.dovy", include_str!("../../../std/learn/datasets.dovy")),
    ("learn.compat.sklearn", "learn/compat/sklearn.dovy", include_str!("../../../std/learn/compat/sklearn.dovy")),
    ("golang", "golang/golang.dovy", include_str!("../../../std/golang/golang.dovy")),
    ("javalib", "javalib/javalib.dovy", include_str!("../../../std/javalib/javalib.dovy")),
    ("cppbridge", "cppbridge/cppbridge.dovy", include_str!("../../../std/cppbridge/cppbridge.dovy")),
    ("rustbridge", "rustbridge/rustbridge.dovy", include_str!("../../../std/rustbridge/rustbridge.dovy")),
    ("rustbridge", "rustbridge/serde.dovy", include_str!("../../../std/rustbridge/serde.dovy")),
    ("python", "python/python.dovy", include_str!("../../../std/python/python.dovy")),
    ("python.numpy", "python/numpy.dovy", include_str!("../../../std/python/numpy.dovy")),
    ("python.pandas", "python/pandas.dovy", include_str!("../../../std/python/pandas.dovy")),
    ("python.polars", "python/polars.dovy", include_str!("../../../std/python/polars.dovy")),
    ("python.matplotlib", "python/matplotlib.dovy", include_str!("../../../std/python/matplotlib.dovy")),
    ("python.scipy", "python/scipy.dovy", include_str!("../../../std/python/scipy.dovy")),
    ("python.sklearn", "python/sklearn.dovy", include_str!("../../../std/python/sklearn.dovy")),
    ("python.xgboost", "python/xgboost.dovy", include_str!("../../../std/python/xgboost.dovy")),
    ("python.lightgbm", "python/lightgbm.dovy", include_str!("../../../std/python/lightgbm.dovy")),
    ("python.onnx", "python/onnx.dovy", include_str!("../../../std/python/onnx.dovy")),
    ("python.huggingface", "python/huggingface.dovy", include_str!("../../../std/python/huggingface.dovy")),
    ("python.opencv", "python/opencv.dovy", include_str!("../../../std/python/opencv.dovy")),
    ("resilience", "resilience/resilience.dovy", include_str!("../../../std/resilience/resilience.dovy")),
    ("schedule", "schedule/cron.dovy", include_str!("../../../std/schedule/cron.dovy")),
    ("schedule", "schedule/scheduler.dovy", include_str!("../../../std/schedule/scheduler.dovy")),
    ("encoding", "encoding/encoding.dovy", include_str!("../../../std/encoding/encoding.dovy")),
    ("encoding.codec", "encoding/codec.dovy", include_str!("../../../std/encoding/codec.dovy")),
    ("encoding.binary", "encoding/binary.dovy", include_str!("../../../std/encoding/binary.dovy")),
    ("encoding.compat.base64", "encoding/compat/base64.dovy", include_str!("../../../std/encoding/compat/base64.dovy")),
    ("cluster", "cluster/cluster.dovy", include_str!("../../../std/cluster/cluster.dovy")),
    ("cluster", "cluster/sim.dovy", include_str!("../../../std/cluster/sim.dovy")),
    ("cluster", "cluster/remote.dovy", include_str!("../../../std/cluster/remote.dovy")),
    ("cluster", "cluster/placement.dovy", include_str!("../../../std/cluster/placement.dovy")),
    ("cluster", "cluster/channel.dovy", include_str!("../../../std/cluster/channel.dovy")),
    ("cluster", "cluster/shard.dovy", include_str!("../../../std/cluster/shard.dovy")),
    ("cluster", "cluster/fence.dovy", include_str!("../../../std/cluster/fence.dovy")),
    ("cluster", "cluster/dataset.dovy", include_str!("../../../std/cluster/dataset.dovy")),
    ("cluster", "cluster/sources.dovy", include_str!("../../../std/cluster/sources.dovy")),
    ("cluster", "cluster/mesh.dovy", include_str!("../../../std/cluster/mesh.dovy")),
    ("cluster", "cluster/plan.dovy", include_str!("../../../std/cluster/plan.dovy")),
    ("cluster", "cluster/members.dovy", include_str!("../../../std/cluster/members.dovy")),
    ("sync", "sync/atomic.dovy", include_str!("../../../std/sync/atomic.dovy")),
    ("sync", "sync/concurrent_map.dovy", include_str!("../../../std/sync/concurrent_map.dovy")),
    ("sync", "sync/concurrent_set.dovy", include_str!("../../../std/sync/concurrent_set.dovy")),
    ("sync", "sync/concurrent_sorted_map.dovy", include_str!("../../../std/sync/concurrent_sorted_map.dovy")),
    ("sync", "sync/concurrent_sorted_set.dovy", include_str!("../../../std/sync/concurrent_sorted_set.dovy")),
    ("sync", "sync/concurrent_queue.dovy", include_str!("../../../std/sync/concurrent_queue.dovy")),
    ("sync", "sync/concurrent_deque.dovy", include_str!("../../../std/sync/concurrent_deque.dovy")),
    ("sync", "sync/concurrent_priority_queue.dovy", include_str!("../../../std/sync/concurrent_priority_queue.dovy")),
    ("sync", "sync/copy_on_write_list.dovy", include_str!("../../../std/sync/copy_on_write_list.dovy")),
    ("sync", "sync/copy_on_write_set.dovy", include_str!("../../../std/sync/copy_on_write_set.dovy")),
    ("sync", "sync/spsc_queue.dovy", include_str!("../../../std/sync/spsc_queue.dovy")),
    ("sync", "sync/work_stealing_deque.dovy", include_str!("../../../std/sync/work_stealing_deque.dovy")),
    ("sync", "sync/skip_list.dovy", include_str!("../../../std/sync/skip_list.dovy")),
    ("tensor", "tensor/tensor.dovy", include_str!("../../../std/tensor/tensor.dovy")),
    ("tensor", "tensor/assertions.dovy", include_str!("../../../std/tensor/assertions.dovy")),
    ("tensor", "tensor/blas.dovy", include_str!("../../../std/tensor/blas.dovy")),
    ("tensor", "tensor/deferred.dovy", include_str!("../../../std/tensor/deferred.dovy")),
    ("tensor", "tensor/npy.dovy", include_str!("../../../std/tensor/npy.dovy")),
    ("tensor", "tensor/ragged.dovy", include_str!("../../../std/tensor/ragged.dovy")),
    ("text", "text/align.dovy", include_str!("../../../std/text/align.dovy")),
    ("text.compat.re", "text/compat/re.dovy", include_str!("../../../std/text/compat/re.dovy")),
    ("net.tls", "net/tls/x509.dovy", include_str!("../../../std/net/tls/x509.dovy")),
    ("net.tls", "net/tls/windows.dovy", include_str!("../../../std/net/tls/windows.dovy")),
    ("net.tls", "net/tls/tls.dovy", include_str!("../../../std/net/tls/tls.dovy")),
    ("net.tls", "net/tls/quic_handshake.dovy", include_str!("../../../std/net/tls/quic_handshake.dovy")),
    ("net.quic", "net/quic/quic.dovy", include_str!("../../../std/net/quic/quic.dovy")),
    ("graphql", "graphql/graphql.dovy", include_str!("../../../std/graphql/graphql.dovy")),
    ("grpc", "grpc/grpc.dovy", include_str!("../../../std/grpc/grpc.dovy")),
    ("grpc", "grpc/proto.dovy", include_str!("../../../std/grpc/proto.dovy")),
    ("proto", "proto/proto.dovy", include_str!("../../../std/proto/proto.dovy")),
    ("proto", "proto/schema.dovy", include_str!("../../../std/proto/schema.dovy")),
    ("security", "security/apikeys.dovy", include_str!("../../../std/security/apikeys.dovy")),
    ("security", "security/carried.dovy", include_str!("../../../std/security/carried.dovy")),
    ("security", "security/defences.dovy", include_str!("../../../std/security/defences.dovy")),
    ("security", "security/introspection.dovy", include_str!("../../../std/security/introspection.dovy")),
    ("security", "security/jwt.dovy", include_str!("../../../std/security/jwt.dovy")),
    ("security", "security/login.dovy", include_str!("../../../std/security/login.dovy")),
    ("security", "security/mutual.dovy", include_str!("../../../std/security/mutual.dovy")),
    ("security", "security/passkeys.dovy", include_str!("../../../std/security/passkeys.dovy")),
    ("security", "security/passwords.dovy", include_str!("../../../std/security/passwords.dovy")),
    ("security", "security/security.dovy", include_str!("../../../std/security/security.dovy")),
    ("security", "security/sessions.dovy", include_str!("../../../std/security/sessions.dovy")),
    ("security", "security/testing.dovy", include_str!("../../../std/security/testing.dovy")),
    ("security", "security/totp.dovy", include_str!("../../../std/security/totp.dovy")),
    (
        "security.settings",
        "security/settings/settings.dovy",
        include_str!("../../../std/security/settings/settings.dovy"),
    ),
    ("sql", "sql/sql.dovy", include_str!("../../../std/sql/sql.dovy")),
    ("sql", "sql/memory.dovy", include_str!("../../../std/sql/memory.dovy")),
    ("sql", "sql/datasource.dovy", include_str!("../../../std/sql/datasource.dovy")),
    ("toml", "toml/toml.dovy", include_str!("../../../std/toml/toml.dovy")),
    ("toml.compat.tomllib", "toml/compat/tomllib.dovy", include_str!("../../../std/toml/compat/tomllib.dovy")),
    ("validation", "validation/rules.dovy", include_str!("../../../std/validation/rules.dovy")),
    ("validation", "validation/translations.dovy", include_str!("../../../std/validation/translations.dovy")),
    ("validation", "validation/validation.dovy", include_str!("../../../std/validation/validation.dovy")),
    ("browser", "browser/browser.dovy", include_str!("../../../std/browser/browser.dovy")),
    ("web", "web/web.dovy", include_str!("../../../std/web/web.dovy")),
    ("web", "web/openapi.dovy", include_str!("../../../std/web/openapi.dovy")),
    ("xml", "xml/xml.dovy", include_str!("../../../std/xml/xml.dovy")),
    ("yaml", "yaml/yaml.dovy", include_str!("../../../std/yaml/yaml.dovy")),
    ("time", "time/instant.dovy", include_str!("../../../std/time/instant.dovy")),
    ("time", "time/date.dovy", include_str!("../../../std/time/date.dovy")),
    ("time", "time/zone.dovy", include_str!("../../../std/time/zone.dovy")),
    ("time", "time/format.dovy", include_str!("../../../std/time/format.dovy")),
    ("time", "time/tzdata.dovy", include_str!("../../../std/time/tzdata.dovy")),
    // The groups (17.2): a package under the name of its group.
    ("format.json", "format/json.dovy", include_str!("../../../std/format/json.dovy")),
    ("format.yaml", "format/yaml.dovy", include_str!("../../../std/format/yaml.dovy")),
    ("format.toml", "format/toml.dovy", include_str!("../../../std/format/toml.dovy")),
    ("format.xml", "format/xml.dovy", include_str!("../../../std/format/xml.dovy")),
    ("format.csv", "format/csv.dovy", include_str!("../../../std/format/csv.dovy")),
    ("format.avro", "format/avro.dovy", include_str!("../../../std/format/avro.dovy")),
    ("format.avro.registry", "format/avro/registry.dovy", include_str!("../../../std/format/avro/registry.dovy")),
    ("format.proto", "format/proto.dovy", include_str!("../../../std/format/proto.dovy")),
    ("format.parquet", "format/parquet.dovy", include_str!("../../../std/format/parquet.dovy")),
    ("interop.go", "interop/go.dovy", include_str!("../../../std/interop/go.dovy")),
    ("interop.python", "interop/python.dovy", include_str!("../../../std/interop/python.dovy")),
    ("interop.python.numpy", "interop/python/numpy.dovy", include_str!("../../../std/interop/python/numpy.dovy")),
    ("interop.python.pandas", "interop/python/pandas.dovy", include_str!("../../../std/interop/python/pandas.dovy")),
    ("interop.python.polars", "interop/python/polars.dovy", include_str!("../../../std/interop/python/polars.dovy")),
    ("interop.python.scipy", "interop/python/scipy.dovy", include_str!("../../../std/interop/python/scipy.dovy")),
    ("interop.python.sklearn", "interop/python/sklearn.dovy", include_str!("../../../std/interop/python/sklearn.dovy")),
    (
        "interop.python.matplotlib",
        "interop/python/matplotlib.dovy",
        include_str!("../../../std/interop/python/matplotlib.dovy"),
    ),
    ("interop.python.xgboost", "interop/python/xgboost.dovy", include_str!("../../../std/interop/python/xgboost.dovy")),
    (
        "interop.python.lightgbm",
        "interop/python/lightgbm.dovy",
        include_str!("../../../std/interop/python/lightgbm.dovy"),
    ),
    ("interop.python.onnx", "interop/python/onnx.dovy", include_str!("../../../std/interop/python/onnx.dovy")),
    (
        "interop.python.huggingface",
        "interop/python/huggingface.dovy",
        include_str!("../../../std/interop/python/huggingface.dovy"),
    ),
    ("interop.python.opencv", "interop/python/opencv.dovy", include_str!("../../../std/interop/python/opencv.dovy")),
    ("interop.rust", "interop/rust.dovy", include_str!("../../../std/interop/rust.dovy")),
    ("interop.cpp", "interop/cpp.dovy", include_str!("../../../std/interop/cpp.dovy")),
    ("interop.java", "interop/java.dovy", include_str!("../../../std/interop/java.dovy")),
    ("observe.log", "observe/log.dovy", include_str!("../../../std/observe/log.dovy")),
    ("observe.metrics", "observe/metrics.dovy", include_str!("../../../std/observe/metrics.dovy")),
    ("observe.metrics.push", "observe/metrics/push.dovy", include_str!("../../../std/observe/metrics/push.dovy")),
    ("observe.trace", "observe/trace.dovy", include_str!("../../../std/observe/trace.dovy")),
    ("observe.otel", "observe/otel.dovy", include_str!("../../../std/observe/otel.dovy")),
    ("observe.perf", "observe/perf.dovy", include_str!("../../../std/observe/perf.dovy")),
    ("ai.ml", "ai/ml.dovy", include_str!("../../../std/ai/ml.dovy")),
    ("ai.ml.cluster", "ai/ml/cluster.dovy", include_str!("../../../std/ai/ml/cluster.dovy")),
    ("ai.ml.device", "ai/ml/device.dovy", include_str!("../../../std/ai/ml/device.dovy")),
    ("ai.learn", "ai/learn.dovy", include_str!("../../../std/ai/learn.dovy")),
    ("ai.tensor", "ai/tensor.dovy", include_str!("../../../std/ai/tensor.dovy")),
    ("ai.gpu", "ai/gpu.dovy", include_str!("../../../std/ai/gpu.dovy")),
    ("ai.gpu.tensor", "ai/gpu/tensor.dovy", include_str!("../../../std/ai/gpu/tensor.dovy")),
    ("media.image", "media/image.dovy", include_str!("../../../std/media/image.dovy")),
    ("media.audio", "media/audio.dovy", include_str!("../../../std/media/audio.dovy")),
    ("media.video", "media/video.dovy", include_str!("../../../std/media/video.dovy")),
];

/// The text of `src/std/PATH`. The worker, which builds this file with each
/// text packed, has no use for it.
#[allow(dead_code)]
pub(crate) fn source(path: &str) -> Option<&'static str> {
    FILES.iter().find(|(_, p, _)| *p == path).map(|(_, _, text)| &**text)
}

/// The top-level modules of the standard library.
pub(crate) fn modules() -> BTreeSet<&'static str> {
    FILES.iter().map(|(p, _, _)| p.split('.').next().unwrap_or(p)).collect()
}

/// The path of each import in `text`: `time` for `import time.{Date}`,
/// `net.tls` for `import net.tls.{TlsConfig}`, `orders.Order` for
/// `import orders.Order`.
pub(crate) fn imported(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let l = l.strip_prefix("pub ").map_or(l, str::trim_start);
            let rest = l.strip_prefix("import ")?.trim_start();
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.')).unwrap_or(rest.len());
            // `import py "module"` needs the `python` package (chapter 15.3).
            if &rest[..end] == "py" && rest[end..].trim_start().starts_with('"') {
                return Some("python");
            }
            Some(without_root(rest[..end].trim_end_matches('.')))
        })
        .collect()
}

/// An import path without Dovy's root (12.2): `format.json` for
/// `dovy.format.json`, and the package's own name where the name under the
/// root is another (`cache` for `dovy.caching`, `dovycache` for
/// `dovy.cache`).
pub(crate) fn without_root(path: &str) -> &str {
    let Some(rest) = path.strip_prefix("dovy.") else { return path };
    let first = rest.split('.').next().unwrap_or(rest);
    let named = dovy_hir::root_name(first);
    if named == first { rest } else { named }
}

/// Whether `text` writes a constraint of the prelude, or a rule of `init`,
/// which bring in the `validation` package with no import (24.1).
pub(crate) fn constrains(text: &str) -> bool {
    text.split('@').skip(1).any(|t| {
        let end = t.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(t.len());
        dovy_hir::is_constraint(&t[..end])
    }) || (text.contains("init {") && text.contains("check("))
        // A composed constraint names those it lists without an `@`.
        || (text.contains("annotation ") && text.contains("= ["))
        // A type with a condition gives `T.checked` to what holds it (32.2).
        || (text.contains(" where ") && text.contains(".checked("))
}

/// What `text`, of a project that chooses `choices` and hides the modules
/// `hides`, imports: as [`imported`], with a Python module that a library
/// of Dovy's own replaces as that library's facade, and `python` only when
/// something still needs it (15.10).
fn imported_native<'a>(
    text: &'a str,
    choices: &'a [String],
    hides: Option<&BTreeSet<String>>,
    names: &dyn Fn(&native::Native) -> Vec<&'a str>,
) -> Vec<&'a str> {
    let modules = native::imports(text);
    if modules.is_empty() {
        return imported(text);
    }
    // `import python` itself stays; the modules are looked at one by one.
    let mut out: Vec<&str> = imported(text);
    if !imports_python(text) {
        out.retain(|p| *p != "python");
    }
    for i in &modules {
        let n = native::of_module(i.target, choices)
            .filter(|n| !native::kept(choices, n))
            .filter(|n| n.provided || !hides.is_some_and(|h| h.contains(n.library)));
        match n {
            Some(n) => {
                out.push(n.facade);
                if !native::only(choices, &n) && !native::gaps(text, i, &names(&n)).is_empty() {
                    out.push("python");
                }
            }
            None => {
                out.push("python");
                if !hides.is_some_and(|h| h.contains("python")) {
                    out.extend(native::typed_module(i.target, choices));
                }
            }
        }
    }
    out
}

/// Whether `text` imports the package `python` by its name.
fn imports_python(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim_start();
        l.strip_prefix("pub ").unwrap_or(l).trim_start().strip_prefix("import ").is_some_and(|r| {
            let r = r.trim_start();
            r.strip_prefix("python").is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
        })
    })
}

/// The names of `n`'s facade.
/// `files` and `deps` are the project's: a dependency may have the facade.
pub(crate) fn facade_names<'a>(n: &native::Native, files: &'a [File], deps: &[(String, String)]) -> Vec<&'a str> {
    if n.provided {
        let (key, rest) = n.facade.split_once('.').map_or((n.facade, ""), |(k, r)| (k, r));
        let Some((_, prefix)) = deps.iter().find(|(k, _)| k == key) else { return Vec::new() };
        let package = if rest.is_empty() { prefix.clone() } else { format!("{prefix}.{rest}") };
        return files.iter().filter(|f| f.package == package).flat_map(|f| native::declared(&f.text)).collect();
    }
    FILES.iter().filter(|(p, _, _)| *p == n.facade).flat_map(|(_, _, t)| native::declared(t)).collect()
}

/// Whether nothing in `files` needs Python: they import no module of it,
/// or only names that Dovy's own libraries have (15.10).
pub fn without_python(files: &[File], file_scope: &[usize], scopes: &[dovy_hir::ProjectScope]) -> bool {
    let hidden = hidden(files, file_scope, scopes);
    files.iter().zip(file_scope).all(|(f, s)| {
        let choices = scopes.get(*s).map_or(&[][..], |s| &s.native);
        let deps = scopes.get(*s).map_or(&[][..], |s| &s.deps);
        !imported_native(&f.text, choices, hidden.get(*s), &|n| facade_names(n, files, deps)).contains(&"python")
    })
}

/// The modules of the standard library each project hides from itself: a
/// package of its own, or a dependency, of that name. A dependency's
/// imports never see the root's packages (12.4).
fn hidden(files: &[File], file_scope: &[usize], scopes: &[dovy_hir::ProjectScope]) -> Vec<BTreeSet<String>> {
    scopes
        .iter()
        .enumerate()
        .map(|(s, scope)| {
            let mut out: BTreeSet<String> = scope.deps.iter().map(|(d, _)| d.clone()).collect();
            for (f, file) in files.iter().enumerate() {
                if file_scope.get(f) != Some(&s) {
                    continue;
                }
                let own = if scope.prefix.is_empty() {
                    Some(file.package.as_str())
                } else {
                    file.package.strip_prefix(&format!("{}.", scope.prefix))
                };
                if let Some(own) = own.filter(|o| !o.is_empty()) {
                    out.insert(own.split('.').next().unwrap_or(own).to_string());
                }
            }
            out
        })
        .collect()
}

/// The standard library package an import path names, or whose
/// declaration it names: the longest package that is the path or starts
/// it (`net.tls` for `net.tls.TlsConfig`).
fn package_of(path: &str) -> Option<&'static str> {
    FILES
        .iter()
        .map(|(p, _, _)| *p)
        .filter(|p| path == *p || path.strip_prefix(p).is_some_and(|r| r.starts_with('.')))
        .max_by_key(|p| p.len())
}

/// Add to `unit` the standard library's packages its files import. Only
/// the packages imported are compiled, and those they import: importing
/// `net` does not compile `net.tls`.
pub fn add(unit: &mut Unit) {
    // A single file has no projects yet: it becomes the first, when it
    // imports from the standard library.
    let single = unit.scopes.is_empty();
    if single {
        unit.scopes.push(dovy_hir::ProjectScope { prefix: String::new(), deps: Vec::new(), ..Default::default() });
        unit.file_scope = vec![0; unit.files.len()];
    }
    let hidden = hidden(&unit.files, &unit.file_scope, &unit.scopes);
    let all: BTreeSet<&str> = modules().into_iter().collect();
    let first = |path: &str| path.split('.').next().unwrap_or(path).to_string();
    let mut wanted: BTreeSet<&str> = BTreeSet::new();
    let mut queue: Vec<&str> = Vec::new();
    for f in 0..unit.files.len() {
        let hides = unit.file_scope.get(f).and_then(|s| hidden.get(*s));
        let text = unit.scan_text(f);
        if constrains(&text) {
            queue.push("validation");
        }
        let choices = unit.file_scope.get(f).and_then(|s| unit.scopes.get(*s)).map_or(&[][..], |s| &s.native);
        let deps = unit.file_scope.get(f).and_then(|s| unit.scopes.get(*s)).map_or(&[][..], |s| &s.deps);
        queue.extend(
            imported_native(&text, choices, hides, &|n| facade_names(n, &unit.files, deps))
                .into_iter()
                .filter(|p| all.contains(first(p).as_str()) && !hides.is_some_and(|h| h.contains(&first(p))))
                .filter_map(package_of),
        );
    }
    while let Some(p) = queue.pop() {
        if !wanted.insert(p) {
            continue;
        }
        for (pkg, _, text) in FILES {
            if *pkg == p {
                let text = dovy_hir::when::settled(text, &[]).unwrap_or_else(|| text.to_string());
                if constrains(&text) && p != "validation" {
                    queue.push("validation");
                }
                queue.extend(
                    imported(&text).into_iter().filter(|p| all.contains(first(p).as_str())).filter_map(package_of),
                );
            }
        }
    }
    let wanted_packages = wanted.clone();
    let wanted: BTreeSet<&str> = wanted.iter().map(|p| p.split('.').next().unwrap_or(p)).collect();
    if wanted.is_empty() {
        if single {
            unit.scopes.clear();
            unit.file_scope.clear();
        }
        return;
    }
    let deps: Vec<(String, String)> = wanted.iter().map(|m| (m.to_string(), format!("std.{m}"))).collect();
    for (s, scope) in unit.scopes.iter_mut().enumerate() {
        for (k, v) in &deps {
            if !hidden[s].contains(k) {
                scope.deps.push((k.clone(), v.clone()));
            }
        }
    }
    let std_scope = unit.scopes.len();
    unit.scopes.push(dovy_hir::ProjectScope { prefix: "std".into(), deps, ..Default::default() });
    for (pkg, path, text) in FILES {
        if !wanted_packages.contains(pkg) {
            continue;
        }
        unit.files.push(File {
            display: format!("<std>/{path}"),
            path: PathBuf::from(format!("<std>/{path}")),
            text: (*text).to_string(),
            package: format!("std.{pkg}"),
            generated: true,
            script: false,
        });
        unit.file_scope.push(std_scope);
    }
}

#[cfg(test)]
mod tests {
    /// The official name of a package (17.2) is the one of its group, for
    /// each package that a group holds.
    #[test]
    fn official_names_are_those_of_the_groups() {
        for (package, _, text) in super::FILES {
            let Some(own) = text.lines().find_map(|l| l.strip_prefix("pub import ")?.strip_suffix(".*")) else {
                continue;
            };
            let code = text.lines().filter(|l| !l.is_empty() && !l.starts_with("//")).count();
            if code == 1 && ["format.", "interop.", "observe.", "ai.", "media."].iter().any(|g| package.starts_with(g))
            {
                assert_eq!(dovy_hir::official_name(own), format!("dovy.{package}"));
            }
        }
        assert_eq!(dovy_hir::official_name("cache"), "dovy.caching");
        assert_eq!(dovy_hir::official_name("net.tls"), "dovy.net.tls");
        let package = |p| dovy_hir::official_package(p).unwrap_or_default();
        assert_eq!(package("postgres"), "dovy.postgres");
        assert_eq!(package("dovydb_sql"), "dovy.db.sql");
        assert_eq!(package("dovycache"), "dovy.cache");
        assert_eq!(package("uishell"), "dovy.ui.shell");
        assert_eq!(package("security_ldap"), "dovy.security.ldap");
        // Another publisher's package has its own name only.
        for other in ["foo", "uikit", "security_foo", "postgres_extras", "dovyfoo"] {
            assert_eq!(package(other), "");
        }
    }

    /// Every file under `src/std/` is compiled in.
    #[test]
    fn every_file_is_listed() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
        let mut found = Vec::new();
        let mut dirs = vec![root.clone()];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "dovy") {
                    found.push(p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"));
                }
            }
        }
        found.sort();
        let mut listed: Vec<String> = super::FILES.iter().map(|(_, p, _)| p.to_string()).collect();
        listed.sort();
        assert_eq!(found, listed);
    }
}
