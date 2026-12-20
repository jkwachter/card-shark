# The official build environment of cardshark: the oldest Linux our packages
# support (manylinux 2_28), with the pinned tools.
# Build and use it with ci/container.py; see BUILDING.md.

ARG BASE=quay.io/pypa/manylinux_2_28_x86_64:2026.12.11-1@sha256:a68affc83eb85ea2d53c3ae9a72166148da53633b0a0e78b09b4ada08d958f5e

# The Rust version is set only in Cargo.toml. A stage of its own, so that other
# changes to that file do not install Rust again.
FROM ${BASE} AS rust-version
COPY Cargo.toml /
RUN sed -n 's/^rust-version = "\([0-9.]*\)"$/\1/p' /Cargo.toml > /rust-version \
    && test -s /rust-version

FROM ${BASE}

ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo
ENV PATH=/opt/cardshark-tools/bin:/opt/cargo/bin:${PATH}

ADD --checksum=sha256:dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13 --chmod=755 \
    https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init /opt/rustup-init
COPY --from=rust-version /rust-version /opt/rust-version
RUN /opt/rustup-init -y --no-modify-path --profile minimal \
        --component rustfmt,clippy --default-toolchain "$(cat /opt/rust-version)" \
    && rustup set auto-self-update disable

COPY ci/tools.txt /opt/tools.txt
RUN /opt/python/cp311-cp311/bin/python -m venv /opt/cardshark-tools \
    && /opt/cardshark-tools/bin/pip install --no-cache-dir --retries 10 \
        --only-binary :all: --require-hashes -r /opt/tools.txt

# The Pythons of the tests: every check uses the first and the last, ci/wheel.py all.
# cardshark itself is installed into them each time, and goes with the container. The
# cache of uv stays, so that ci/wheel.py can install without a network. Both share their files.
COPY ci/python.txt /opt/python.txt
ENV CARDSHARK_PYTHONS=/opt/cardshark-pythons UV_CACHE_DIR=/opt/uv-cache
RUN for python in 3.11:cp311 3.12:cp312 3.13:cp313 3.14:cp314 3.15.3:cp315; do \
        uv venv --no-python-downloads --python "/opt/python/${python#*:}-${python#*:}/bin/python" "${CARDSHARK_PYTHONS}/${python%:*}" \
        && UV_HTTP_RETRIES=15 uv pip install --python "${CARDSHARK_PYTHONS}/${python%:*}/bin/python" \
            --require-hashes --only-binary :all: -r /opt/python.txt || exit 1; \
    done

# Build output goes to a volume: a folder shared with Windows is slow, and
# would mix Linux and Windows output.
ENV CARGO_TARGET_DIR=/target
# Downloaded crates go to a volume that all checkouts share. It must hold all of
# Cargo's home: Cargo's lock file lies beside the downloads, and without it two
# containers would unpack the same crate at once and fail.
ENV CARGO_HOME=/cargo
WORKDIR /cardshark
