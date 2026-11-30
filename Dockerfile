# planner server OCI image (docs/technical-spec/operations.md O1, O6, O7).

FROM rust:1.100.0-slim-trixie AS builder
# tpl v0.1.3 for the build-time code generation (architecture.md CG1, CG5), verified against the
# release's SHA256SUMS before it is put on PATH.
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl \
    && rm -rf /var/lib/apt/lists/* \
    && case "$(uname -m)" in \
         x86_64|aarch64) arch="$(uname -m)" ;; \
         *) echo "tpl v0.1.3 has no release for $(uname -m)" >&2; exit 1 ;; \
       esac \
    && archive="tpl-v0.1.3-${arch}-unknown-linux-musl.tar.gz" \
    && cd /tmp \
    && curl -fsSLO "https://github.com/FlavioCFOliveira/tpl/releases/download/v0.1.3/${archive}" \
    && curl -fsSLO https://github.com/FlavioCFOliveira/tpl/releases/download/v0.1.3/SHA256SUMS \
    && grep " ${archive}\$" SHA256SUMS | sha256sum -c - \
    && tar -xzf "${archive}" -C /usr/local/bin tpl \
    && rm -f "${archive}" SHA256SUMS \
    && tpl version
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p planner-server

FROM debian:stable-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 planner \
    && useradd --system --uid 10001 --gid planner --no-create-home --shell /usr/sbin/nologin planner \
    && mkdir -p /var/lib/planner/photos \
    && chown -R planner:planner /var/lib/planner
COPY --from=builder /src/target/release/planner-server /usr/local/bin/planner-server
# O6: listen on all interfaces inside the container. O7: PLANNER_TRUSTED_PROXIES is left at its
# loopback default; the operator sets it to the reverse proxy's address.
ENV PLANNER_LISTEN_ADDR=0.0.0.0:8080 \
    PLANNER_PHOTO_DIR=/var/lib/planner/photos
EXPOSE 8080
VOLUME /var/lib/planner/photos
USER 10001:10001
ENTRYPOINT ["planner-server"]
