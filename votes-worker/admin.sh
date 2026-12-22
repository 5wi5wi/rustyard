#!/usr/bin/env bash
# Looks after app requests. D1_WHERE=--local uses the database of `wrangler dev`.
set -euo pipefail
cd "$(dirname "$0")"

usage() {
  cat >&2 <<'TEXT'
usage: admin.sh pending               requests that wait for a decision
       admin.sh approve <id>          show it on the site
       admin.sh reject <id>           never show it, and take no more votes
       admin.sh building <id>         mark it as being built, or take the mark off
       admin.sh rename <id> <name>    correct how it is spelled
       admin.sh misses                the searches that failed most
TEXT
  exit 1
}

# What reaches the SQL is checked here: only digits as an id, and names
# without quotes.
id() {
  [[ "${1:-}" =~ ^[0-9]{1,9}$ ]] || usage
}

run() {
  npx -y wrangler@4.176.0 d1 execute rustyard-votes "${D1_WHERE:---remote}" --command "$1"
}

change() {
  run "UPDATE requests SET $2 WHERE id = $1 RETURNING id, name, status, building"
}

case "${1:-}" in
  pending)
    run "SELECT r.id, r.name, COUNT(v.device) AS votes FROM requests r LEFT JOIN votes v ON v.request_id = r.id WHERE r.status = 'pending' GROUP BY r.id ORDER BY votes DESC, r.id LIMIT 100"
    ;;
  approve)
    id "${2:-}"
    change "$2" "status = 'approved'"
    ;;
  reject)
    id "${2:-}"
    change "$2" "status = 'rejected'"
    ;;
  building)
    id "${2:-}"
    change "$2" "building = 1 - building"
    ;;
  rename)
    id "${2:-}"
    name="${3:-}"
    LC_ALL=C
    [[ "$name" =~ ^[A-Za-z0-9\ .+#\&-]{2,60}$ ]] || usage
    # The same as registry::normalize for these characters.
    key=$(printf '%s' "$name" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9')
    [ -n "$key" ] || usage
    change "$2" "name = '$name', key = '$key'"
    ;;
  misses)
    run "SELECT term, kind, SUM(n) AS searches, COUNT(*) AS days FROM misses GROUP BY term, kind ORDER BY searches DESC, term LIMIT 100"
    ;;
  *) usage ;;
esac
