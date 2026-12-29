# ZigZag with the files in modifications/ applied, as a Linux container image.
# Built by .github/workflows/web-release.yml and published to
# ghcr.io/<owner>/zigzag.
# Build locally from the repository root:
#   docker build -f modifications/v6/Dockerfile -t zigzag .
# Uses BuildKit cache mounts (Docker 23 and newer have BuildKit on by default)
# so repeated builds reuse the Cargo registry and compiled dependencies.

FROM rust:1-bookworm AS build

RUN apt-get update && apt-get install -y --no-install-recommends \
        pkg-config libssl-dev libx11-dev libx11-xcb-dev libxcb-render0-dev \
        libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev \
        libxkbcommon-x11-dev libwayland-dev libgl1-mesa-dev \
        libegl1-mesa-dev libgl1-mesa-dri libxcursor1 libxrandr2 libxi6 \
        fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src
COPY . .

# Fork: build as an official copy so the app uses the official API server
# (zigzag.diy / api.zigzag.diy). Our changes only add features.
ENV ZIGZAG_OFFICIAL_BUILD=1

# modifications/apply.sh checks the tree with git, so make a baseline commit
# for the copied sources first. The cache-mounted target folder is not part of
# the image, so the three programs are copied to /out in the same step.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    git init -q \
    && git add -A \
    && git -c user.name=build -c user.email=build@localhost commit -qm base \
    && bash modifications/apply.sh apply \
    && cargo build --locked --release --features gui,ble,connect-direct \
        --bin zigzag-studio --bin zigzag --bin zigzag-mcp \
    && ./target/release/zigzag-studio --help | grep -q 'usage: zigzag-studio' \
    && ./target/release/zigzag --version \
    && mkdir -p /out \
    && cp target/release/zigzag-studio target/release/zigzag \
          target/release/zigzag-mcp /out/

FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates curl libssl3 libx11-6 libx11-xcb1 libxcursor1 \
        libxrandr2 libxi6 libxcb1 libxcb-render0 libxcb-shape0 \
        libxcb-xfixes0 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 \
        libwayland-cursor0 libwayland-egl1 libgl1 libegl1 libgl1-mesa-dri \
        libdbus-1-3 libfontconfig1 fonts-dejavu-core xdg-utils zenity \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 10001 zigzag

# The programs look for fonts beside themselves (fonts/fonts.json).
WORKDIR /opt/zigzag
COPY --from=build /out/zigzag-studio /out/zigzag /out/zigzag-mcp ./
COPY --from=build /src/fonts ./fonts
COPY --from=build /src/LICENSE /src/NOTICE /src/THIRD-PARTY-NOTICES.md ./

# Fail the image build if the packaged programs cannot start with these
# libraries, then keep the files owned by the unprivileged user.
RUN ./zigzag --version \
    && ./zigzag-studio --help | grep -q 'usage: zigzag-studio' \
    && chown -R zigzag:zigzag /opt/zigzag

ENV HOME=/home/zigzag \
    PATH=/opt/zigzag:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
WORKDIR /home/zigzag
USER zigzag

# zigzag-studio opens the editor on $DISPLAY; add --mcp-stdio for a headless
# MCP session. zigzag and zigzag-mcp (the MCP server) are on PATH too.
CMD ["zigzag-studio"]
