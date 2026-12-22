#!/bin/sh
set -eu

# Support optional PUID/PGID user-switching when running as root (drop-in parity with legacy PHP Koillection).
# When running as non-root or when neither PUID nor PGID is set, exec the server binary directly.
if [ "$(id -u)" -eq 0 ] && { [ -n "${PUID:-}" ] || [ -n "${PGID:-}" ]; }; then
    USER_NAME="koillection"
    TARGET_UID="${PUID:-1001}"
    TARGET_GID="${PGID:-1001}"

    if [ "$(id -g "$USER_NAME")" -ne "$TARGET_GID" ]; then
        groupmod -o -g "$TARGET_GID" "$USER_NAME"
    fi
    if [ "$(id -u "$USER_NAME")" -ne "$TARGET_UID" ]; then
        usermod -o -u "$TARGET_UID" "$USER_NAME"
    fi

    UPLOADS_PATH="${UPLOADS_DIR:-/uploads}"
    mkdir -p "$UPLOADS_PATH" /app/config/jwt
    chown -R "$USER_NAME":"$USER_NAME" "$UPLOADS_PATH" /app/config/jwt

    CAP_ARGS=""
    if [ -r /proc/self/status ]; then
        CAP_BND=$(awk '/^CapBnd/ {print $2}' /proc/self/status 2>/dev/null || echo 0)
        if [ $(( 0x${CAP_BND:-0} >> 10 & 1 )) -eq 1 ]; then
            CAP_ARGS="--inh-caps=+net_bind_service --ambient-caps=+net_bind_service"
        fi
    fi

    # shellcheck disable=SC2086
    exec setpriv --reuid="$TARGET_UID" --regid="$TARGET_GID" --init-groups $CAP_ARGS /app/koillection-server "$@"
fi

exec /app/koillection-server "$@"
