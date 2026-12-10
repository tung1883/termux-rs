# termux-rs shell integration for bash: source it from ~/.bashrc.
# Sends OSC 133 marks (prompt, command, output, exit code) and OSC 7 (working directory), so that the terminal knows
# where every command and its output are. Programs can then read them with OSC 7770 (see bench/scripts/agent-snapshot.sh).
[ -n "$__RS_INTEGRATION" ] && return
__RS_INTEGRATION=1
__rs_precmd() {
  local s=$?
  printf '\e]133;D;%s\a' "$s"
  printf '\e]7;file://%s%s\a' "${HOSTNAME:-localhost}" "$PWD"
  return $s
}
PROMPT_COMMAND="__rs_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
PS1='\[\e]133;A\a\]'"$PS1"'\[\e]133;B\a\]'
PS0='\e]133;C\a'
