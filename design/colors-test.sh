mkdir -p ~/.termux
cat > ~/.termux/colors.properties <<'EOT'
background=#101a30
foreground=#e0e8ff
cursor=#ffcc00
color1=#ff5577
color2=#55dd88
color4=#6699ff
EOT
termux-reload-settings
clear
printf '\033[31mred->pink\033[0m \033[32mgreen\033[0m \033[34mblue\033[0m  theme applied via colors.properties\n'
