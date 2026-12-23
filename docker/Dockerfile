FROM --platform=$BUILDPLATFORM casjaysdev/rust:latest AS builder

ARG PROJECT_ORG
ARG PROJECT_NAME
ARG VERSION=devel
ARG COMMIT_ID=N/A
ARG BUILD_EPOCH=0
ARG TARGETARCH

WORKDIR /app
COPY . .

RUN test -n "$PROJECT_ORG" && test -n "$PROJECT_NAME" && \
    case "$TARGETARCH" in \
      amd64) TARGET=x86_64-unknown-linux-musl ;; \
      arm64) TARGET=aarch64-unknown-linux-musl ;; \
      *) echo "Unsupported Docker target architecture: $TARGETARCH" >&2; exit 64 ;; \
    esac && \
    unset RUSTUP_TOOLCHAIN && \
    VERSION="$VERSION" COMMIT_ID="$COMMIT_ID" BUILD_EPOCH="$BUILD_EPOCH" \
      cargo --config .cargo/release-paths.toml \
      --config "target.$TARGET.rustflags=['-C','target-feature=+crt-static']" \
      zigbuild --release --target "$TARGET" && \
    mkdir -p /out && \
    cp "target/$TARGET/release/$PROJECT_NAME" "/out/$PROJECT_NAME"

FROM alpine:latest

ARG PROJECT_ORG
ARG PROJECT_NAME
ARG VERSION=devel

RUN apk add --no-cache ca-certificates tini && \
    apk upgrade --no-cache busybox busybox-binsh ssl_client

COPY --from=builder /out/${PROJECT_NAME} /usr/local/bin/${PROJECT_NAME}
COPY docker/rootfs/ /

RUN chmod 0755 "/usr/local/bin/$PROJECT_NAME" /usr/local/bin/entrypoint.sh

ENV PROJECT_NAME=${PROJECT_NAME}
ENV PKMGR_CONTAINER=1
STOPSIGNAL SIGTERM
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
  CMD /usr/local/bin/$PROJECT_NAME --version

ENTRYPOINT ["tini", "-p", "SIGTERM", "--", "/usr/local/bin/entrypoint.sh"]
CMD ["--help"]
