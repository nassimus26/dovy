# Container images

Dovy and each of its products are published as container images for linux/amd64 and linux/arm64, with every release from 0.3.0. They are on three registries: the GitHub Container Registry, Quay.io and Docker Hub. **Every build of Dovy and of its products runs on the smallest Linux image**: built on musl, `dovy`, Dovy-DB, Dovy-Cache, Dovy-Broker and the programs you build with `dovy` are fully static, so they run on Alpine, or on an empty image (`FROM scratch`) that holds nothing but the program: no shell, no package manager, nothing to patch but the program itself.

The images are OCI images: Docker, Podman, containerd, Kubernetes and every other OCI runtime run them.

## The images

| Image | What it is | Ports | Tags |
|---|---|---|---|
| `dovy` | The `dovy` command on Debian, with the C toolchain it links with and clang for release builds; `dovy` is the entry point and `/work` the working directory | | `latest`, each version (`0.5.7`) |
| `dovy:alpine` | The same on Alpine, with a static `dovy` built on musl; the programs it builds are static | | `alpine`, `0.5.7-alpine` |
| `dovy-db` | [Dovy-DB](../products/db/docs/README.md), for PostgreSQL clients, alone or as a cluster | 5432, cluster 7700 | `latest`, each version |
| `dovy-cache` | [Dovy-Cache](../products/cache/docs/README.md), for Redis clients | 6379, metrics 9121 | `latest`, each version |
| `dovy-broker` | [Dovy-Broker](../products/broker/docs/README.md), for Kafka clients | 9092, metrics 9308 | `latest`, each version |

The three servers are static programs on an empty image with only CA certificates (for TLS to other services, such as S3). Each runs as an unprivileged user (65532), keeps its data in the volume `/data`, and takes its usual options after the image name, which replace the defaults.

## Registries

Each image has the same name on every registry, and the registries hold the same bytes; pick the one you prefer.

| Registry | Name | Example |
|---|---|---|
| GitHub Container Registry | `ghcr.io/nassimus26/<image>` | `ghcr.io/nassimus26/dovy-db:0.5.7` |
| Quay.io | `quay.io/dovynassim/<image>` | `quay.io/dovynassim/dovy-db:0.5.7` |
| Docker Hub | `docker.io/nassimus2600/<image>` | `docker.io/nassimus2600/dovy-db:0.5.7` |

Pin a version (`:0.5.7`) in production; `latest` follows each release.

## The toolchain

Build and run a project without installing anything:

```sh
docker run --rm -v "$PWD":/work ghcr.io/nassimus26/dovy new hello
cd hello && docker run --rm -v "$PWD":/work ghcr.io/nassimus26/dovy run
```

Use it in CI, or as the base of your own build image (`FROM ghcr.io/nassimus26/dovy:0.5.7`).

## Your program on an empty image

A program built on `dovy:alpine` is static, so its own image needs nothing else:

```dockerfile
FROM ghcr.io/nassimus26/dovy:alpine AS build
WORKDIR /work
COPY . .
RUN dovy build --release -o /app

FROM scratch
COPY --from=build /app /app
ENTRYPOINT ["/app"]
```

A program that makes TLS connections needs CA certificates too: add `COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/` to the second stage. From any other system, `dovy build --target linux-x64-musl` (or `linux-arm64-musl`) builds the same static program ([Cross-platform](20-cross-platform.md)).

## Dovy-DB

```sh
docker run -d --name db -p 5432:5432 -e DOVY_DB_PASSWORD=secret -v dovydb:/data ghcr.io/nassimus26/dovy-db
psql "host=localhost user=dovy password=secret"
```

The default command is `--listen 0.0.0.0:5432 --data /data`.

| Setting | How |
|---|---|
| The first user | `DOVY_DB_USER` (default `dovy`) with `DOVY_DB_PASSWORD`, or `DOVY_DB_PASSWORD_FILE` for a Docker or Kubernetes secret |
| More users | `--user NAME:PASSWORD_FILE`, once per user; clients authenticate with SCRAM-SHA-256 |
| No password | Refused when listening beyond the loopback interface, unless `--trust` is given |
| TLS | `--tls-cert FILE --tls-key FILE` (PEM chain, PKCS#8 key), and `--require-tls` to refuse plain connections |
| Stop | `docker stop` sends SIGTERM: the server stops accepting, then syncs the database |

A cluster runs the same image on each node, with its id, its cluster address and the seeds; it waits for `--nodes` nodes before it serves. Ranges keep 3 replicas (`--replicas`), are split as they grow, and move by themselves when a node joins or is lost for `--lost-after` seconds (10). A node added later takes `--join`:

```sh
docker run -d --name db1 --network dovy -v db1:/data -e DOVY_DB_PASSWORD=secret ghcr.io/nassimus26/dovy-db \
  --listen 0.0.0.0:5432 --data /data --node-id 1 --cluster db1:7700 --seeds db1:7700 --nodes 3
# db2 and db3 the same, with --node-id 2 / 3 and --cluster db2:7700 / db3:7700
docker run -d --name db4 --network dovy -v db4:/data -e DOVY_DB_PASSWORD=secret ghcr.io/nassimus26/dovy-db \
  --listen 0.0.0.0:5432 --data /data --node-id 4 --cluster db4:7700 --seeds db1:7700,db2:7700 --join
```

Every node answers SQL. [Clusters](../products/db/docs/clusters.md) explains ranges, rebalancing and failover.

## Dovy-Cache

```sh
docker run -d -p 6379:6379 ghcr.io/nassimus26/dovy-cache --bind 0.0.0.0 --port 6379 --requirepass secret
redis-cli -a secret PING
```

The default command is `--bind 0.0.0.0 --port 6379 --metrics-port 9121`, with no password: give `--requirepass` (or ACL users) on any network others reach. Options follow Redis's names: `--maxmemory 512mb --maxmemory-policy allkeys-lru`, TLS with `--tls-port`, `--tls-cert-file` and `--tls-key-file`. A cluster gives each node `--node-id`, `--cluster HOST:PORT`, `--seeds` and `--nodes`, with `--dir /data` to keep its logs across restarts ([Operations](../products/cache/docs/operations.md), [Clusters](../products/cache/docs/clusters.md)).

## Dovy-Broker

```sh
docker run -d -p 9092:9092 -v stream:/data ghcr.io/nassimus26/dovy-broker
```

Before 0.6 this image was named `dovy-stream`. That name still gives the same image.

The default command is `--listen 0.0.0.0:9092 --advertise localhost --data /data --metrics 0.0.0.0:9308`. Kafka clients connect to the address the broker advertises, so publish the same port on the host (`-p 9092:9092`), and on any other network set `--advertise` to the host name clients use. SASL (`--sasl`, `--scram-user NAME:FILE`), TLS (`--tls-cert`, `--tls-key`), tiered storage (`--tier-s3 s3://bucket/prefix`) and clusters (`--node-id`, `--cluster`, `--seeds`, `--nodes`) are in [Operations](../products/broker/docs/operations.md) and [Clusters](../products/broker/docs/clusters.md).

## Without containers

The same static servers are attached to each [release](https://github.com/nassimus26/dovy/releases/latest) as `dovy-db-linux-x64.tar.gz`, `dovy-cache-linux-x64.tar.gz` and `dovy-broker-linux-x64.tar.gz` (and `-arm64`), each with its software bill of materials; they run on any Linux. The static `dovy` for Alpine and other musl systems is `dovy-linux-x64-musl.tar.gz` (and `-arm64-musl`).

## How they are made

The release workflow builds `dovy` and the servers on Alpine on an x64 and an Arm runner (`tools/packaging/build-musl.sh`), checks that each server is static and starts on an empty image, attaches them to the release, then packs them into the images without compiling again (`tools/packaging/server.Dockerfile`, `Dockerfile`, `Dockerfile.alpine`) and pushes them to the three registries.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
