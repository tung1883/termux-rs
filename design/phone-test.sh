printf '\033[1;32mtermux-rs\033[0m on \033[1mGalaxy A22\033[0m\n'
printf '\033[31mred\033[0m \033[32mgreen\033[0m \033[34mblue\033[0m \033[4munder\033[0m \033[7minv\033[0m \033[9mstrike\033[0m\n'
printf '\033[38;2;255;128;0mtruecolor\033[0m \033[48;5;27m 256 \033[0m \033[2mdim\033[0m\n'
printf 'box: \342\224\214\342\224\200\342\224\200\342\224\254\342\224\200\342\224\200\342\224\220  caf\303\251 \303\261\n'
i=16; while [ $i -lt 40 ]; do printf '\033[48;5;%dm  ' $i; i=$((i+1)); done; printf '\033[0m\n'
seq 1 12
