#!/usr/bin/env bash
# A missing reference package must name the failed URL and HTTP status.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

cat >"$tmp/dpkg" <<'STUB'
#!/usr/bin/env bash
echo amd64
STUB
cat >"$tmp/curl" <<'STUB'
#!/usr/bin/env bash
for arg in "$@"; do
    case "$arg" in
        https://*) printf '%s\n' "$arg" >>"$REFERENCE_REQUESTS" ;;
    esac
done
# curl -f fails with status 22 and write-out still reports the HTTP status.
echo 404
exit 22
STUB
cat >"$tmp/apt-get" <<'STUB'
#!/usr/bin/env bash
for arg in "$@"; do
    case "$arg" in
        *.deb) touch "$REFERENCE_INSTALL" ;;
    esac
done
STUB
chmod +x "$tmp/dpkg" "$tmp/curl" "$tmp/apt-get"

status=0
PATH="$tmp:$PATH" REFERENCE_REQUESTS="$tmp/requests" REFERENCE_INSTALL="$tmp/installed" \
    bash "$repo/scripts/oracle/install-reference-debs.sh" 1.39.7 \
    bcachefs-kernel-dkms bcachefs-tools >"$tmp/stdout" 2>"$tmp/stderr" || status=$?

if [ "$status" -eq 0 ] || [ -e "$tmp/installed" ]; then
    echo "FAIL  a missing reference package reached apt or returned success" >&2
    exit 1
fi
url="$(head -n 1 "$tmp/requests")"
if ! grep -F "$url" "$tmp/stderr" | grep -q 'HTTP 404'; then
    echo "FAIL  the download error did not name $url and HTTP 404 on stderr" >&2
    exit 1
fi
if grep -q 'apt-get exited' "$tmp/stderr"; then
    echo "FAIL  a download failure was attributed to apt-get" >&2
    exit 1
fi

echo "PASS  a missing reference package names its URL and HTTP status"
