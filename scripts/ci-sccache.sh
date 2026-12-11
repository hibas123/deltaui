# Source in a CI build step to use the shared Memcached compiler cache.
ci_sccache_start() {
    if [ -z "${SCCACHE_MEMCACHED_ENDPOINT:-}" ]; then
        echo "sccache: no cache endpoint configured"
        return 0
    fi

    if ! command -v sccache >/dev/null 2>&1; then
        case "$(uname -m)" in
            x86_64) arch=x86_64 ;;
            aarch64|arm64) arch=aarch64 ;;
            *) echo "sccache: unsupported architecture"; return 0 ;;
        esac
        version=0.19.0
        artifact="sccache-v$version-$arch-unknown-linux-musl"
        url="https://github.com/mozilla/sccache/releases/download/v$version/$artifact.tar.gz"
        if ! scratch=$(mktemp -d); then
            echo "sccache: could not create a temporary directory, building without it"
            return 0
        fi
        if ! (curl -fsSL --retry 2 -o "$scratch/sccache.tar.gz" "$url" &&
            tar -xzf "$scratch/sccache.tar.gz" -C "$scratch" &&
            install -m 0755 "$scratch/$artifact/sccache" /usr/local/bin/sccache); then
            rm -rf "$scratch"
            echo "sccache: could not install it, building without it"
            return 0
        fi
        rm -rf "$scratch"
    fi

    if sccache --start-server >/dev/null 2>&1; then
        export RUSTC_WRAPPER=sccache CARGO_INCREMENTAL=0 SCCACHE_IGNORE_SERVER_IO_ERROR=1
        CI_SCCACHE_ENABLED=1
        echo "sccache: enabled ($(sccache --version))"
    else
        echo "sccache: could not start it, building without it"
    fi
}
