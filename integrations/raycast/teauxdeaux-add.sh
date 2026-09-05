#!/bin/bash
# @raycast.schemaVersion 1
# @raycast.title Add to teauxdeaux
# @raycast.mode compact
# @raycast.packageName teauxdeaux
# @raycast.icon ✓
# @raycast.argument1 { "type": "text", "placeholder": "Call the bank tomorrow 4pm #finance !urgent" }
#
# @raycast.description Capture straight into teauxdeaux. Runs the same two-stage
#   parse as ⌘K, so natural-language dates and #tag @list !urgent all work.
# @raycast.author hritish

SECRET="${TEAUXDEAUX_SECRET:-PASTE_YOUR_SECRET_HERE}"
URL="${TEAUXDEAUX_URL:-http://localhost:4321}"

response=$(curl -sS --fail-with-body -m 12 -X POST "$URL/api/ingest" \
  -H "Content-Type: application/json" \
  -H "x-teauxdeaux-secret: $SECRET" \
  -d "$(printf '%s' "$1" | python3 -c 'import json,sys; print(json.dumps({"text": sys.stdin.read(), "source": "raycast"}))')" \
  2>&1) || { echo "teauxdeaux: $response"; exit 1; }

printf '%s' "$response" | python3 -c '
import json, sys
try:
    t = json.load(sys.stdin)
except Exception:
    print("teauxdeaux: unexpected response"); raise SystemExit(1)
bits = [t["title"]]
if t.get("due_date"):  bits.append(t["due_date"])
if t.get("due_time"):  bits.append(t["due_time"])
elif t.get("daypart"): bits.append(t["daypart"])
if t.get("is_urgent"):    bits.append("urgent")
if t.get("is_important"): bits.append("important")
print("Added: " + " · ".join(bits))
'
