printf '\033]111\007\033]104\007\033[6 q'
mkdir -p ~/.termux
echo 'terminal-cursor-blink-rate=600' > ~/.termux/termux.properties
termux-reload-settings 2>/dev/null
echo "bar cursor + reset + blink 600ms"
