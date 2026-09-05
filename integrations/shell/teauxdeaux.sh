# Shell capture. Source this from ~/.zshrc:
#   source /path/to/teauxdeaux/integrations/shell/teauxdeaux.sh
#
# Usage:  td buy milk tomorrow
#         td "ship the spike friday !urgent"

export TEAUXDEAUX_URL="${TEAUXDEAUX_URL:-http://localhost:4321}"
# export TEAUXDEAUX_SECRET="..."   # from ~/.config/teauxdeaux/config.toml

td() {
  if [ -z "$TEAUXDEAUX_SECRET" ]; then
    echo "td: set TEAUXDEAUX_SECRET (see ~/.config/teauxdeaux/config.toml)" >&2
    return 1
  fi
  local text="$*"
  curl -sS --fail-with-body -X POST "$TEAUXDEAUX_URL/api/ingest" \
    -H "Content-Type: application/json" \
    -H "x-teauxdeaux-secret: $TEAUXDEAUX_SECRET" \
    -d "$(python3 -c 'import json,sys; print(json.dumps({"text": sys.argv[1], "source": "shell"}))' "$text")" \
  | python3 -c 'import json,sys; t=json.load(sys.stdin); print("→", t["title"], t.get("due_date") or "")'
}
