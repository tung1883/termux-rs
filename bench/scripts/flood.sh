# background flood for latency-under-load tests; no '=' in the output (that is the probe's marker byte)
timeout 120 yes 'abcdefghij 0123456789 abcdefghij 0123456789 abcdefghij 0123456789 abcdefghij' &
