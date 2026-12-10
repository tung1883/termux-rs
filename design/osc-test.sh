printf '\033]4;1;rgb:ff/00/ff\007'
printf '\033[31mred-became-magenta\033[0m\n'
printf '\033]11;rgb:10/20/50\007'
printf 'background set to dark blue via OSC 11\n'
r=$(bash -c 'printf "\033]11;?\007" >/dev/tty; IFS= read -rs -t 2 -d "\\" x </dev/tty; printf "%s" "$x"' | od -An -c | tr -s ' ' | head -2)
echo "OSC11 reply: $r"
printf '\033[4 q'; echo "underline cursor next"
