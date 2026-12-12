#!/usr/bin/env bash
# On the PC: the SAME training (train.py, all folds, same data) on the GPU and on the CPU, with nvidia-smi sampled once a second during the GPU run.
# Usage: gpu_bench.sh DATA.pkl OUTDIR      (evidence: OUTDIR/gpu-bench.txt)
set -eo pipefail
PY=~/orderml/venv/bin/python; T=/root/aip/order-ml/src/tools/order-ml
D=$1; O=${2:-data/gpu-bench}; mkdir -p $O
{
echo "== nvidia-smi before"; nvidia-smi --query-gpu=name,utilization.gpu,memory.used,memory.total --format=csv
for dev in cuda cpu; do
  echo "== train.py on ORDERML_DEVICE=$dev"
  if [ $dev = cuda ]; then
    (while true; do nvidia-smi --query-gpu=utilization.gpu,memory.used --format=csv,noheader | sed "s/^/gpu-sample /"; nvidia-smi --query-compute-apps=pid,name,used_memory --format=csv,noheader | sed "s/^/gpu-proc /"; sleep 1; done) > $O/smi.log &
    SP=$!
  fi
  /usr/bin/time -f "wall %e s, user+sys %U+%S s" env ORDERML_DEVICE=$dev nice -n 10 $PY $T/train.py $D $O/$dev 2>&1 | grep -E "^fold|device|POOLED|^   (xgb|lgb|mlp|hand|kind|control)|wall"
  if [ $dev = cuda ]; then kill $SP; fi
done
echo "== GPU samples during the cuda run (utilization, memory; max over the run)"
grep gpu-sample $O/smi.log | awk '{u=$2+0; m=$4+0; if(u>mu)mu=u; if(m>mm)mm=m; s+=u; n++} END{printf "samples %d, mean utilization %.1f %%, peak utilization %d %%, peak memory %d MiB\n", n, s/n, mu, mm}'
echo "-- the same samples while no training ran (the other GPU users: the owner's desktop, WSL), first 5:"; head -5 $O/smi.log
echo "-- processes seen on the GPU:"; grep gpu-proc $O/smi.log | sort | uniq -c | sort -rn | head -5
} 2>&1 | tee $O/gpu-bench.txt
