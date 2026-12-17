# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The image published as ghcr.io/nassimus26/dovy by release.yml: the `dovy`
# of a release on Debian, with the C toolchain `dovy build` links with, and clang for release builds.
#
#   docker run --rm -v "$PWD":/work ghcr.io/nassimus26/dovy run
#
# The build context holds dovy-linux-x64.tar.gz and dovy-linux-arm64.tar.gz
# from the release; buildx picks the one for the platform it builds.
FROM debian:bookworm-slim
ARG TARGETARCH
ARG VERSION
LABEL org.opencontainers.image.source="https://github.com/nassimus26/dovy" \
      org.opencontainers.image.description="Compiler, build tool and language server for the Dovy language" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.opencontainers.image.url="https://dovy.cc" \
      org.opencontainers.image.version="${VERSION}"
RUN apt-get update \
 && apt-get install -y --no-install-recommends build-essential clang ca-certificates git \
 && rm -rf /var/lib/apt/lists/*
COPY dovy-linux-*.tar.gz /tmp/
RUN case "$TARGETARCH" in amd64) t=x64 ;; arm64) t=arm64 ;; *) echo "no dovy for $TARGETARCH" >&2; exit 1 ;; esac \
 && tar -xzf "/tmp/dovy-linux-$t.tar.gz" -C /tmp \
 && install -m 755 "/tmp/dovy-linux-$t/dovy" /usr/local/bin/dovy \
 && mkdir -p /usr/share/doc/dovy && cp /tmp/dovy-linux-$t/LICENSE-* /tmp/dovy-linux-$t/NOTICE /usr/share/doc/dovy/ \
 && rm -rf /tmp/dovy-linux-* \
 && dovy --version
WORKDIR /work
ENTRYPOINT ["dovy"]
CMD ["--help"]
