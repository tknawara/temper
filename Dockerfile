# syntax=docker/dockerfile:1.19@sha256:b6afd42430b15f2d2a4c5a02b919e98a525b785b1aaff16747d2f623364e39b6
FROM rust:1.98.0-bookworm@sha256:82150a52ec202c1b14d7817e14516c392bb7f5cfebd88f1ed531cb37ebd39922 AS toolchain
ENV CARGO_BUILD_JOBS=4
# Snapshot repositories make operating-system tooling an explicit dated input.
RUN rm -f /etc/apt/sources.list.d/debian.sources && printf '%s\n' \
    'deb [check-valid-until=no] https://snapshot.debian.org/archive/debian/20260820T000000Z bookworm main' \
    'deb [check-valid-until=no] https://snapshot.debian.org/archive/debian-security/20260820T000000Z bookworm-security main' \
    > /etc/apt/sources.list \
    && apt-get update && apt-get install -y --no-install-recommends \
    musl-tools python3 python3-venv shellcheck shfmt binutils git ca-certificates redis-server \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add --toolchain 1.98.0 clippy rustfmt \
    && rustup target add --toolchain 1.98.0 x86_64-unknown-linux-musl \
    && python3 -m venv /opt/quality \
    && /opt/quality/bin/pip install --no-cache-dir ruff==0.14.1 tree-sitter==0.25.2 tree-sitter-rust==0.24.0 \
       jsonschema==4.25.1 attrs==25.4.0 jsonschema-specifications==2025.9.1 \
       referencing==0.37.0 rpds-py==0.28.0 typing-extensions==4.15.0 \
    && chmod -R a+rX /usr/local/rustup /usr/local/cargo
RUN cargo +1.98.0 install --locked cargo-audit --version 0.22.2 \
    && chmod -R a+rX /usr/local/cargo
ENV PATH="/opt/quality/bin:${PATH}" RUSTUP_TOOLCHAIN=1.98.0 CARGO_BUILD_JOBS=4 \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
    CC_x86_64_unknown_linux_musl=musl-gcc
WORKDIR /work
COPY catalog/packs/git-loose-objects/0.2.0/starters/rust /opt/exercise-fetch
RUN cargo fetch --locked --manifest-path /opt/exercise-fetch/Cargo.toml \
    && chmod -R a+rX /usr/local/cargo/registry
RUN mkdir -p /cache/cargo /cache/target && chmod 1777 /cache /cache/cargo /cache/target \
    && CARGO_HOME=/cache/cargo cargo fetch --locked --manifest-path /opt/exercise-fetch/Cargo.toml \
    && chmod -R a+rwX /cache/cargo \
    && printf '%s\n' 'Signature: 8a477f597d28d172789f06886806bc55' > /cache/target/CACHEDIR.TAG

FROM toolchain AS source
COPY . .
ARG CACHE_NAMESPACE=temper-v2
ARG RUST_TARGET=x86_64-unknown-linux-musl

FROM source AS checks
ARG GATE
ARG GATE_NONCE
ENV TEMPER_IN_CONTAINER=1 TEMPER_EVIDENCE_DIR=/evidence
RUN --mount=type=cache,id=${CACHE_NAMESPACE}-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${CACHE_NAMESPACE}-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=${CACHE_NAMESPACE}-1.98.0-gnu-checks,target=/work/target,sharing=locked \
    test -n "$GATE_NONCE" && python3 dev/checks.py "$GATE"
FROM scratch AS checks-export
COPY --from=checks /evidence/ /

FROM source AS release-build
ARG SOURCE_DIGEST
ARG LOCK_DIGEST
ARG SOURCE_EPOCH=0
ENV SOURCE_DATE_EPOCH=${SOURCE_EPOCH}
RUN --mount=type=cache,id=${CACHE_NAMESPACE}-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${CACHE_NAMESPACE}-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=${CACHE_NAMESPACE}-1.98.0-${RUST_TARGET}-release,target=/work/target,sharing=locked \
    if [ "$RUST_TARGET" != x86_64-unknown-linux-musl ]; then echo "unsupported release target: $RUST_TARGET" >&2; exit 1; fi \
    && test -f Cargo.lock && test -n "$SOURCE_DIGEST" && test -n "$LOCK_DIGEST" \
    && python3 -c 'import tomllib; assert tomllib.load(open("rust-toolchain.toml", "rb"))["toolchain"]["channel"] == "1.98.0", "toolchain pin mismatch"' \
    && python3 dev/cache_inputs.py --target "$RUST_TARGET" --release \
    && cargo fetch --locked \
    && cargo build --release --locked --target "$RUST_TARGET" -p temper-cli \
    && mkdir -p /out && cp "target/$RUST_TARGET/release/temper" /out/temper \
    && cp LICENSE /out/LICENSE \
    && python3 dev/artifact.py manifest /out "$SOURCE_DIGEST" "$LOCK_DIGEST" "$RUST_TARGET" \
    && chmod -R a+rX /out
FROM scratch AS release-export
COPY --from=release-build /out/ /

FROM ubuntu:24.04@sha256:224a1869083a311ef3f13648a154ba79832fbef6364d31493642ca03082da254 AS formal-toolchain
COPY --from=toolchain /etc/ssl/certs/ /etc/ssl/certs/
RUN rm -f /etc/apt/sources.list.d/ubuntu.sources && printf '%s\n' \
    'deb [check-valid-until=no] https://snapshot.ubuntu.com/ubuntu/20260910T000000Z/ noble main universe' \
    'deb [check-valid-until=no] https://snapshot.ubuntu.com/ubuntu/20260910T000000Z/ noble-updates main universe' \
    'deb [check-valid-until=no] https://snapshot.ubuntu.com/ubuntu/20260910T000000Z/ noble-security main universe' \
    > /etc/apt/sources.list \
    && apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl unzip build-essential python3 openjdk-21-jre-headless libgmp10 git \
    && rm -rf /var/lib/apt/lists/*
COPY --from=toolchain /usr/local/cargo/bin/rustup /opt/cargo/bin/rustup
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo CARGO_BUILD_JOBS=4 PATH="/opt/cargo/bin:${PATH}"
RUN mkdir -p /opt/cargo/bin \
    && for command in cargo rustc rustdoc; do ln -s rustup "/opt/cargo/bin/$command"; done \
    && rustup toolchain install 1.98.0 --profile minimal --component rustc-dev --component llvm-tools \
    && rustup default 1.98.0 && chmod -R a+rX /opt/rustup /opt/cargo
ADD --chmod=0644 --checksum=sha256:936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88 https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar /opt/tla/tla2tools.jar
ADD --checksum=sha256:b3c2554d3dd2198772ea8c814639a024fe9c390eac0ec25f4f444ad446a7dd28 https://github.com/tlaplus/tlapm/releases/download/1.6.0-pre/tlapm-1.6.0-pre-x86_64-linux-gnu.tar.gz /tmp/tlapm.tar.gz
ADD --checksum=sha256:13d01e134c0620c3b29770874707d16c33b3d227c843a489c8ceb744d43c0a16 https://github.com/verus-lang/verus/releases/download/release/0.2026.09.06.8dea4a2/verus-0.2026.09.06.8dea4a2-x86-linux.zip /tmp/verus.zip
ADD --checksum=sha256:7288c49a5bd6dbafd7b0b0d1f65956b91672da24b08f09242919af159be3418e https://github.com/Z3Prover/z3/releases/download/z3-4.16.0/z3-4.16.0-x64-glibc-2.39.zip /tmp/z3.zip
RUN mkdir -p /opt/tlapm && tar -xzf /tmp/tlapm.tar.gz -C /opt/tlapm --strip-components=1 \
    && unzip -q /tmp/verus.zip -d /opt && unzip -q /tmp/z3.zip -d /opt \
    && rm /tmp/tlapm.tar.gz /tmp/verus.zip /tmp/z3.zip
ENV PATH="/opt/verus-x86-linux:/opt/tlapm/bin:/opt/cargo/bin:${PATH}" \
    RUSTUP_TOOLCHAIN=1.98.0 TLC_JAR=/opt/tla/tla2tools.jar TLAPM=/opt/tlapm/bin/tlapm \
    VERUS=/opt/verus-x86-linux/verus VERUS_Z3_PATH=/opt/z3-4.16.0-x64-glibc-2.39/bin/z3
WORKDIR /work
FROM formal-toolchain AS formal-checks
COPY . .
COPY --from=release-build /out/temper /opt/temper
ARG GATE
ARG GATE_NONCE
ARG CACHE_NAMESPACE=temper-v2
ENV TEMPER_EVIDENCE_DIR=/evidence TEMPER_BIN=/opt/temper
# Preserve read-only snapshots during checks, then permit nonroot local export.
RUN --mount=type=cache,id=${CACHE_NAMESPACE}-formal-registry,target=/opt/cargo/registry,sharing=locked \
    --mount=type=cache,id=${CACHE_NAMESPACE}-formal-git,target=/opt/cargo/git,sharing=locked \
    --mount=type=cache,id=${CACHE_NAMESPACE}-1.98.0-gnu-formal,target=/work/target,sharing=locked \
    test -n "$GATE_NONCE" && python3 dev/formal.py "$GATE" \
    && chmod -R u+rwX /evidence
FROM scratch AS formal-export
COPY --from=formal-checks /evidence/ /
