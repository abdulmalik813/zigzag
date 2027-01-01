# ZigZag crates cache image.
#
# Holds the Rust toolchain, the studio's Linux build libraries, and every
# crate from the workspace and the three WebAssembly lockfiles already
# downloaded into /usr/local/cargo. Builds that use this image do not download
# crates again.
FROM rust:1-bookworm

RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl git pkg-config python3 \
        libssl-dev libx11-dev libx11-xcb-dev libxcb-render0-dev \
        libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev \
        libxkbcommon-x11-dev libwayland-dev libgl1-mesa-dev \
        libegl1-mesa-dev libgl1-mesa-dri libxcursor1 libxrandr2 libxi6 \
        xvfb xauth dbus-x11 fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/*

RUN rustup target add wasm32-unknown-unknown

WORKDIR /src
COPY . .

RUN cargo fetch --locked \
    && cargo fetch --locked --manifest-path wasm/Cargo.toml \
    && cargo fetch --locked --manifest-path wasm/editor/Cargo.toml \
    && cargo fetch --locked --manifest-path wasm/editor/icons/Cargo.toml
