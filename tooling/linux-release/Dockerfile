FROM ubuntu:22.04

ARG QT_VERSION=6.12.1
ARG AQTINSTALL_VERSION=3.3.0
ARG RUST_VERSION=1.97.1
# Keep the versioned download and checksum paired; continuous replaces its asset.
ARG APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
ARG GIT_VERSION=2.39.5
ARG GIT_SHA256=c58da92c378df4a986ca33266897a7397e86c22ee266a284d8c2432c39066b59

ENV DEBIAN_FRONTEND=noninteractive
ENV PATH="/opt/Qt/${QT_VERSION}/gcc_64/bin:/root/.cargo/bin:${PATH}"
ENV QMAKE="/opt/Qt/${QT_VERSION}/gcc_64/bin/qmake"
# Release runners sit behind a flaky connection: every download retries.
ENV CARGO_NET_RETRY=10
ENV CURL_RETRY="--retry 6 --retry-all-errors --retry-delay 10 --connect-timeout 30"

RUN printf 'Acquire::Retries "6";\nAcquire::http::Timeout "60";\n' > /etc/apt/apt.conf.d/80-retries

RUN apt-get update -qq \
    && apt-get install -y --no-install-recommends \
        binutils \
        ca-certificates \
        clang \
        cmake \
        cpio \
        curl \
        dpkg-dev \
        file \
        g++ \
        gcc \
        git \
        libcurl4-openssl-dev \
        libexpat1-dev \
        libfuse2 \
        libdbus-1-3 \
        libdbus-1-dev \
        libegl1 \
        libfontconfig1 \
        libgl-dev \
        libglib2.0-0 \
        libwayland-client0 \
        libwayland-cursor0 \
        libwayland-egl1 \
        libx11-xcb1 \
        libxcb-cursor0 \
        libxcb-icccm4 \
        libxcb-image0 \
        libxcb-keysyms1 \
        libxcb-randr0 \
        libxcb-render-util0 \
        libxcb-shape0 \
        libxcb-xinerama0 \
        libxcb-xkb1 \
        libxkbcommon-x11-0 \
        liblzma-dev \
        make \
        patchelf \
        pkg-config \
        python3-pip \
        rpm \
        ruby-dev \
        unzip \
        xauth \
        xvfb \
        xz-utils \
        zip \
        zlib1g-dev \
        zstd \
    && rm -rf /var/lib/apt/lists/*

# Qt's prebuilt Linux release, the one the application bundles privately.
RUN for attempt in 1 2 3 4 5; do pip3 install --no-cache-dir "aqtinstall==${AQTINSTALL_VERSION}" && break; sleep 15; done \
    && for attempt in 1 2 3 4 5; do \
         aqt install-qt linux desktop "${QT_VERSION}" linux_gcc_64 --outputdir /opt/Qt -m qtwaylandcompositor && break; \
         sleep 30; \
       done \
    && qmake -query QT_VERSION | grep -qx "${QT_VERSION}"

RUN apt-get update -qq \
    && apt-get install -y --no-install-recommends libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Cross toolchain for the Linux arm64 remote helper: the same Ubuntu 22.04 glibc floor, and an
# emulator so the built helper can report its build.
RUN apt-get update -qq \
    && apt-get install -y --no-install-recommends \
        binutils-aarch64-linux-gnu \
        gcc-aarch64-linux-gnu \
        libc6-dev-arm64-cross \
        qemu-user \
    && rm -rf /var/lib/apt/lists/*

# The checksum pins the tarball; the second host only covers an outage of the first.
RUN for host in cdn.kernel.org mirrors.edge.kernel.org; do \
        curl $CURL_RETRY -fsSL \
            "https://${host}/pub/software/scm/git/git-${GIT_VERSION}.tar.xz" \
            -o /tmp/git.tar.xz && break; \
        rm -f /tmp/git.tar.xz; \
    done \
    && echo "${GIT_SHA256}  /tmp/git.tar.xz" | sha256sum -c - \
    && mkdir /tmp/git-source \
    && tar -xJf /tmp/git.tar.xz -C /tmp/git-source --strip-components=1 \
    && make -C /tmp/git-source -j2 prefix=/usr/local NO_GETTEXT=YesPlease NO_TCLTK=YesPlease all \
    && make -C /tmp/git-source prefix=/usr/local NO_GETTEXT=YesPlease NO_TCLTK=YesPlease install \
    && rm -rf /tmp/git-source /tmp/git.tar.xz \
    && test "$(git --version)" = "git version ${GIT_VERSION}"

RUN retry() { for attempt in 1 2 3 4 5; do "$@" && return 0; sleep 15; done; return 1; } \
    && curl $CURL_RETRY --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o /tmp/rustup-init.sh \
    && retry sh /tmp/rustup-init.sh -y --profile minimal --default-toolchain "${RUST_VERSION}" \
    && rm /tmp/rustup-init.sh \
    && retry rustup component add --toolchain "${RUST_VERSION}" rustfmt clippy \
    && retry rustup target add --toolchain "${RUST_VERSION}" aarch64-unknown-linux-gnu \
    && rustc --version \
    && cargo --version

RUN for attempt in 1 2 3 4 5; do gem install --no-document fpm -v 1.16.0 && break; sleep 15; done \
    && fpm --version

# Asset 324406736 is appimagetool 1.9.1 x86_64. Use the asset API because the
# browser download endpoint can return persistent 504s even while the asset is available.
# Anonymous API calls share a 60/hour limit per IP, which hosted runners exhaust (HTTP 403);
# CI passes its token as the optional build secret github_token, never as a layer or argument.
RUN --mount=type=secret,id=github_token \
    set -- \
    && if [ -s /run/secrets/github_token ]; then \
         set -- -H "Authorization: Bearer $(cat /run/secrets/github_token)"; \
       fi \
    && curl $CURL_RETRY -fsSL "$@" -H "Accept: application/octet-stream" \
        https://api.github.com/repos/AppImage/appimagetool/releases/assets/324406736 \
        -o /usr/local/bin/appimagetool \
    && echo "${APPIMAGETOOL_SHA256}  /usr/local/bin/appimagetool" | sha256sum -c - \
    && chmod 0755 /usr/local/bin/appimagetool

WORKDIR /work/GitLama
