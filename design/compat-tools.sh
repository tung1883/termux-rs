tmux kill-server 2>/dev/null
clear
echo "git:    $(git --version)"
echo "ssh:    $(ssh -V 2>&1)"
echo "python: $(python -c 'import sys; print("py", sys.version.split()[0], "utf8:", "日本語 é ✓")')"
echo "fzf:    $(printf 'alpha\nbeta\ngamma\n' | fzf -f gam)"
echo "less:   $(less --version | head -1)"
python - <<'PY'
import time, sys
for i in range(0, 101, 20):
    sys.stdout.write("\rprogress [" + "#" * (i // 5) + " " * (20 - i // 5) + "] %3d%%" % i); sys.stdout.flush(); time.sleep(0.15)
print()
PY
echo COMPAT_TOOLS_DONE
