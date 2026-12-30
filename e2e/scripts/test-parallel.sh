#!/usr/bin/env bash
set -euo pipefail

# Runs the E2E tests against koillection-rs on several stacks at once.
#
#   test-parallel.sh <release|dev> [Playwright arguments]
#
# Builds the image once (see BUILD in the Dockerfile) and starts E2E_STACKS separate stacks from it.
# One Playwright process with one worker per stack runs the tests: a worker that is free takes the
# next test, and Playwright itself makes sure that every test runs once and reports all failures.
# The stacks, their data and the images are removed at the end, also after a failure.

export E2E_BUILD="$1"
shift
STACKS="${E2E_STACKS:-4}"
# Unique, so that several runs do not disturb each other
export E2E_PROJECT="koi-e2e-$$"

cd "$(dirname "${BASH_SOURCE[0]}")/.."

stack() { # number, Compose arguments...
    local number="$1"
    shift
    docker compose ${QUIET:+--progress quiet} -p "${E2E_PROJECT}-${number}" -f docker-compose.e2e.yml -f docker-compose.parallel.yml \
        --profile rust-yew --profile runner "$@"
}

QUIET=""
RUNNER=""
cleanup() {
    [ -z "${RUNNER}" ] || docker rm -f "${RUNNER}" >/dev/null || true
    for ((i = 1; i <= STACKS; i++)); do
        stack "$i" down -v --remove-orphans >/dev/null 2>&1 &
    done
    wait
    docker image rm "${E2E_PROJECT}-koillection-rust" "${E2E_PROJECT}-git-server" >/dev/null 2>&1 || true
}
trap cleanup EXIT
# Without this, the Bash of macOS reports success after Ctrl+C
trap 'exit 130' INT TERM

echo "=== Building the images (${E2E_BUILD}) ==="
stack 1 build koillection-rust git-server

QUIET=1
echo "=== Starting ${STACKS} stacks ==="
docker volume create koillection_e2e_node_modules >/dev/null
pids=()
for ((i = 1; i <= STACKS; i++)); do
    stack "$i" up -d --wait koillection-rust git-server mock-http mock-oidc &
    pids+=("$!")
done
for i in "${!pids[@]}"; do
    wait "${pids[$i]}" || {
        echo "Stack $((i + 1)) did not start" >&2
        stack "$((i + 1))" logs --tail 50 >&2
        exit 1
    }
done

# The runner belongs to the first stack and also joins the network and volumes of the others
mounts=()
for ((i = 1; i <= STACKS; i++)); do
    mounts+=(-v "${E2E_PROJECT}-${i}_e2e_uploads:/stacks/${i}/uploads"
        -v "${E2E_PROJECT}-${i}_e2e_git:/stacks/${i}/git"
        -v "${E2E_PROJECT}-${i}_mock_http_files:/stacks/${i}/mock-http")
done
RUNNER="$(stack 1 run -d "${mounts[@]}" -e TARGET=rust-yew -e E2E_STACKS="${STACKS}" -e E2E_PROJECT="${E2E_PROJECT}" \
    playwright sleep infinity)"
for ((i = 2; i <= STACKS; i++)); do
    docker network connect "${E2E_PROJECT}-${i}_default" "${RUNNER}"
done

docker exec "${RUNNER}" scripts/install.sh

# Set by scripts/check.py while Cargo runs
if [ -e "${E2E_WAIT_WHILE_EXISTS:-}" ]; then
    echo "=== Waiting for Cargo ==="
    while [ -e "${E2E_WAIT_WHILE_EXISTS}" ]; do sleep 1; done
fi
docker exec "${RUNNER}" npx playwright test "$@"
