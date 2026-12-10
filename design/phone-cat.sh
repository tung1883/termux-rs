s=$(date +%s%N)
cat /data/local/tmp/tb/ascii16.bin
e=$(date +%s%N)
echo
echo ELAPSED_MS $(( (e-s)/1000000 ))
