#!/usr/bin/env bash
# On the PC: the generator over every blueprint of bp-other/bp (the owner's collection, copied there; never in the repo), one file per
# blueprint, patterns already seen in earlier files skipped. Usage: gen_all.sh BIN HOODS_PER_BP THREADS
BIN=${1:-./bin/aipbot-gen4}; N=${2:-8000}; T=${3:-8}
cd /root/aip/order-ml
SKIP=data/ms1.jsonl,data/ci1.jsonl
for f in bp-other/bp/*.litematic; do
  tag=$(basename "$f" .litematic)
  if [ -s "data/$tag.jsonl" ] && [ -n "${DONE_OK:-}" ]; then SKIP="$SKIP,data/$tag.jsonl"; continue; fi
  $BIN sequence mlrank-gen "$f" --data bin/data.json --out "data/$tag.jsonl" --tag "$tag" --hoods "$N" --threads "$T" --seed 21 --paths 6 --swaps 3 --skip "$SKIP" 2>&1 | grep -E "MLGEN|mlrank-gen:|error|sequence:" | cut -c1-300
  [ -s "data/$tag.jsonl" ] && SKIP="$SKIP,data/$tag.jsonl"
done
echo ALLDONE
