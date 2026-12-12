#!/usr/bin/env bash
# On the PC: prep -> train (5 folds, export) -> mlrank-eval on the held-out hoods of every blueprint -> end metric. Usage: [THREADS=4] final.sh BIN OUTDIR (training on the GPU: train.py default device)
set -eo pipefail
BIN=${1:-./bin/aipbot-gen4}; OUT=${2:-data/final}
cd /root/aip/order-ml
PY=~/orderml/venv/bin/python; T=src/tools/order-ml
mkdir -p $OUT
$PY $T/prep.py $OUT/all.pkl data/ci1.jsonl data/ms1.jsonl data/b*.jsonl 2>&1 | tee $OUT/prep.log
$PY $T/train.py $OUT/all.pkl $OUT 2>&1 | grep -v -i warn | grep -v eval_set | tee $OUT/train.log
tags=""
for h in $OUT/holdout-*.jsonl; do
  tag=$(basename $h .jsonl); tag=${tag#holdout-}
  case $tag in ms) bp=bp/mainstorage.litematic;; ci) bp=src/tests/fixtures/CI-build.litematic;; *) bp=bp-other/bp/$tag.litematic;; esac
  $BIN sequence mlrank-eval $bp --data bin/data.json --hoods $h --model $OUT/model.json --out $OUT/eval-$tag.jsonl --random 8 --temp 0.3 --threads ${THREADS:-4}
  tags="$tags $tag"
done
(cd $T && $PY evaluate.py /root/aip/order-ml/$OUT $tags) | tee $OUT/end-metric.log
echo FINALDONE
