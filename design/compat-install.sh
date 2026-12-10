export DEBIAN_FRONTEND=noninteractive
pkg update -y 2>&1 | tail -3
pkg install -y vim tmux htop git openssh python fzf less nano 2>&1 | tail -8
echo COMPAT_INSTALL_DONE
