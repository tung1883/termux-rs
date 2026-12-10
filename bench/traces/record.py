#!/usr/bin/env python3
"""Record real terminal programs' output through a PTY (run inside Linux/WSL).

usage: record.py <outdir> [name ...]
Each scenario spawns a program in an 80x24 PTY (TERM=xterm-256color, UTF-8), sends scripted keystrokes with delays,
and writes the raw bytes the program emitted to <outdir>/<name>.bin. These are the "real app" traces used by the
conformance diff (bench/src/bin/conformance.rs) and the replay benchmarks.
"""
import fcntl
import os
import pty
import select
import shutil
import struct
import subprocess
import sys
import tempfile
import termios
import time

COLS, ROWS = 80, 24
ESC = b"\x1b"


def record(argv, keys, out, cwd=None, env_extra=None, settle=0.6, total_timeout=25):
    env = dict(os.environ, TERM="xterm-256color", LANG="C.UTF-8", LC_ALL="C.UTF-8", COLUMNS=str(COLS), LINES=str(ROWS))
    env.update(env_extra or {})
    pid, fd = pty.fork()
    if pid == 0:
        if cwd:
            os.chdir(cwd)
        os.execvpe(argv[0], argv, env)
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))
    data = bytearray()
    start = time.time()

    def drain(wait):
        end = time.time() + wait
        while time.time() < end:
            r, _, _ = select.select([fd], [], [], 0.05)
            if r:
                try:
                    chunk = os.read(fd, 65536)
                except OSError:
                    return False
                if not chunk:
                    return False
                data.extend(chunk)
        return True

    alive = drain(settle + 0.6)
    for delay, k in keys:
        if not alive or time.time() - start > total_timeout:
            break
        try:
            os.write(fd, k)
        except OSError:
            break
        alive = drain(delay)
    drain(0.5)
    try:
        os.kill(pid, 9)
    except ProcessLookupError:
        pass
    try:
        os.waitpid(pid, 0)
    except ChildProcessError:
        pass
    with open(out, "wb") as f:
        f.write(bytes(data))
    return len(data)


def sh(cmd):
    return ["bash", "--norc", "--noprofile", "-c", cmd]


def main():
    outdir = sys.argv[1]
    only = set(sys.argv[2:])
    os.makedirs(outdir, exist_ok=True)
    tmp = tempfile.mkdtemp()
    repo = os.path.join(tmp, "repo")
    os.makedirs(repo)
    subprocess.run(
        "git init -q . && git config user.email a@b.c && git config user.name t && "
        "for i in $(seq 1 12); do echo line$i >> f.txt; git add f.txt; git commit -q -m \"commit number $i\"; "
        "if [ $((i % 4)) = 0 ]; then git checkout -q -b b$i; echo x >> g$i; git add g$i; git commit -q -m branch$i; git checkout -q -; fi; done",
        shell=True, cwd=repo, check=False, executable="/bin/bash",
    )
    sample = os.path.join(tmp, "sample.txt")
    with open(sample, "w") as f:
        for i in range(1, 200):
            f.write(f"line {i:03d}: the quick brown fox jumps over the lazy dog 0123456789\n")
    utf = os.path.join(tmp, "utf8.txt")
    with open(utf, "w", encoding="utf8") as f:
        f.write("ascii line\ncafé naïve résumé\n日本語のテキスト 한국어 中文\nПривет мир ελληνικά\n")
        f.write("box: ┌─┬─┐ │ │ │ └─┴─┘  ╔═╦═╗ ║ ║ ║ ╚═╩═╝\nblocks: ▁▂▃▄▅▆▇█ ░▒▓\nsymbols: ✓ ★ → ∑ ≠ © € £\n")
        f.write("combining: é ä ñ  wide+narrow: 日a本b語c\nemoji: 😀 🎉 👍 ❤️\n")

    scenarios = {
        "ls-color": (sh("ls --color=always -la /usr/bin | head -80"), [(0.5, b"")]),
        "git-graph": (sh("git log --graph --color=always --oneline --all; git status; git diff HEAD~3 --color=always | head -50"), [(0.5, b"")], repo),
        "seq-flood": (sh("seq 1 3000"), [(0.5, b"")]),
        "utf8-text": (sh(f"cat {utf}"), [(0.5, b"")]),
        "less-pages": (["less", sample], [(0.3, b" "), (0.3, b" "), (0.3, b"b"), (0.3, b"G"), (0.3, b"gg"), (0.3, b"/fox\r"), (0.3, b"n"), (0.3, b"q")]),
        "vim-edit": (["vim", "-u", "NONE", "-N", "--noplugin", sample],
                     [(0.4, b":set number\r"), (0.3, b"G"), (0.3, b"gg"), (0.3, b"5jdd"), (0.3, b"ihello vim " + ESC), (0.3, b"/lazy\r"),
                      (0.3, b"\x06"), (0.3, b"\x02"), (0.3, b":set cursorline\r"), (0.3, b":syntax on\r"), (0.4, b":q!\r")]),
        "nano-edit": (["nano", "--nohelp" if False else "-I", sample],
                      [(0.4, b"typing in nano "), (0.3, b"\x17"), (0.3, b"fox\r"), (0.3, b"\x0b"), (0.3, b"\x07"), (0.3, ESC + b"x"), (0.4, b"\x18"), (0.3, b"n")]),
        "tmux-split": (["tmux", "-f", "/dev/null", "new-session", "-x", str(COLS), "-y", str(ROWS), "bash --norc --noprofile"],
                       [(0.6, b"echo pane-one; ls --color=always /etc | head -5\r"), (0.5, b"\x02%"), (0.6, b"echo pane-two\r"), (0.5, b"\x02\""),
                        (0.6, b"seq 1 12\r"), (0.5, b"\x02o"), (0.4, b"echo back\r"), (0.5, b"\x02z"), (0.5, b"\x02z"), (0.4, b"\x02d")]),
        "man-page": (["man", "ls"], [(0.6, b" "), (0.3, b" "), (0.3, b"/color\r"), (0.3, b"q")]),
        "top-batch": (sh("top -b -n 1 | head -30"), [(0.8, b"")]),
        "sgr-rainbow": (sh("for i in $(seq 0 255); do printf '\\033[48;5;%dm  ' $i; done; printf '\\033[0m\\n'; "
                           "printf '\\033[1mbold\\033[0m \\033[3mital\\033[0m \\033[4munder\\033[0m \\033[7minv\\033[0m \\033[9mstrike\\033[0m "
                           "\\033[38;2;255;100;0mtruecolor\\033[0m \\033[4:3mcurly\\033[0m\\n'"), [(0.5, b"")]),
        "scroll-region": (sh("printf '\\033[1;1H\\033[2J'; for i in $(seq 1 24); do echo row$i; done; "
                             "printf '\\033[5;15r\\033[5;1H'; for i in $(seq 1 30); do echo region$i; done; printf '\\033[r\\033[24;1Hdone\\n'"), [(0.5, b"")]),
        "alt-screen": (sh("printf 'main screen text\\n\\033[?1049h\\033[2J\\033[HALT SCREEN\\n\\033[10;10Hmid\\033[?1049l after\\n'"), [(0.5, b"")]),
    }
    vt = os.environ.get("VTTEST") or shutil.which("vttest")
    if vt:
        # vttest: pick a menu, then press <RETURN> through its screens, then exit
        for m, label in [(1, "cursor"), (2, "screen"), (3, "charsets"), (8, "vt102"), (9, "bugs"), (11, "xterm")]:
            scenarios[f"vttest-{m}-{label}"] = ([vt], [(0.5, (f"{m}" + chr(13)).encode())] + [(0.15, bytes([13]))] * 45 + [(0.3, b"0" + bytes([13]))])
    for name, spec in scenarios.items():
        if only and name not in only:
            continue
        argv, keys = spec[0], spec[1]
        cwd = spec[2] if len(spec) > 2 else tmp
        if shutil.which(argv[0]) is None:
            print(f"skip {name}: {argv[0]} not installed")
            continue
        n = record(argv, keys, os.path.join(outdir, name + ".bin"), cwd=cwd)
        print(f"{name:14s} {n:8d} bytes")
    shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
