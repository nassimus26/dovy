# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# The images of the servers, published by release.yml for each of
# dovy-db, dovy-cache and dovy-broker:
#
#   docker buildx build ctx --target dovy-db --build-arg NAME=dovy-db ...
#
# Each is the static server (build-musl.sh) on an empty image: no shell,
# no package manager, nothing to patch but the server. CA certificates are
# added for TLS to others (S3 tiering, replication), and the server runs
# as an unprivileged user with its data in the volume /data.
#
# The build context holds NAME-linux-x64.tar.gz and NAME-linux-arm64.tar.gz
# from the release, and this file.
# Alpine carries the CA bundle (ca-certificates-bundle) already.
FROM --platform=$BUILDPLATFORM alpine:3.21 AS files
ARG TARGETARCH
ARG NAME
COPY *.tar.gz /tmp/
RUN case "$TARGETARCH" in amd64) t=x64 ;; arm64) t=arm64 ;; *) echo "no $NAME for $TARGETARCH" >&2; exit 1 ;; esac \
 && mkdir -p /out/usr/local/bin /out/usr/share/doc/$NAME /out/data /out/tmp /out/etc/ssl/certs \
 && tar -xzf "/tmp/$NAME-linux-$t.tar.gz" -C /tmp \
 && install -m 755 "/tmp/$NAME-linux-$t/$NAME" /out/usr/local/bin/$NAME \
 && if [ "$NAME" = dovy-broker ]; then ln -s dovy-broker /out/usr/local/bin/dovy-stream; fi \
 && cp /tmp/$NAME-linux-$t/LICENSE-* /tmp/$NAME-linux-$t/NOTICE /out/usr/share/doc/$NAME/ \
 && cp /etc/ssl/certs/ca-certificates.crt /out/etc/ssl/certs/ \
 && echo "dovy:x:65532:65532:dovy:/data:/sbin/nologin" > /out/etc/passwd \
 && echo "dovy:x:65532:" > /out/etc/group \
 && chown 65532:65532 /out/data && chmod 1777 /out/tmp

FROM scratch AS server
ARG NAME
ARG VERSION
ARG DESCRIPTION
LABEL org.opencontainers.image.source="https://github.com/nassimus26/dovy" \
      org.opencontainers.image.description="${DESCRIPTION}" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.opencontainers.image.url="https://dovy.cc" \
      org.opencontainers.image.version="${VERSION}"
COPY --from=files /out/ /
ENV SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
USER 65532:65532
VOLUME /data
WORKDIR /data

# Each server listens on every interface of the container, with its data
# in /data; arguments after the image name replace these defaults.

# PostgreSQL clients on 5432. DOVY_DB_PASSWORD (or DOVY_DB_PASSWORD_FILE)
# sets the password of DOVY_DB_USER ("dovy" by default); without one it
# refuses to start, unless given --trust.
FROM server AS dovy-db
EXPOSE 5432 7700
ENTRYPOINT ["/usr/local/bin/dovy-db"]
CMD ["--listen", "0.0.0.0:5432", "--data", "/data"]

# Redis clients on 6379, metrics on 9121.
FROM server AS dovy-cache
EXPOSE 6379 9121
ENTRYPOINT ["/usr/local/bin/dovy-cache"]
CMD ["--bind", "0.0.0.0", "--port", "6379", "--metrics-port", "9121"]

# The image is also published as dovy-stream, its name before 0.5.7, and has
# the command under both.
# Kafka clients on 9092 (told to connect to localhost: set --advertise to
# the host name clients use), metrics on 9308.
FROM server AS dovy-broker
EXPOSE 9092 9308
ENTRYPOINT ["/usr/local/bin/dovy-broker"]
CMD ["--listen", "0.0.0.0:9092", "--advertise", "localhost", "--data", "/data", "--metrics", "0.0.0.0:9308"]
