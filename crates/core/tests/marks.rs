use termux_core::screen::Terminal;

fn run(t: &mut Terminal, s: &str) {
    t.feed(s.as_bytes());
}

/// A shell session as OSC 133 shells print it: prompt, typed command, output, finish.
fn one_command(t: &mut Terminal, cmd: &str, out: &str, code: i32) {
    run(t, "\x1b]133;A\x07$ \x1b]133;B\x07");
    run(t, cmd);
    run(t, "\r\n\x1b]133;C\x07");
    run(t, out);
    run(t, &format!("\x1b]133;D;{code}\x07"));
}

#[test]
fn commands_are_recorded_with_output_and_exit_code() {
    let mut t = Terminal::new(40, 10, 100);
    one_command(&mut t, "echo hi", "hi\r\n", 0);
    one_command(&mut t, "false", "", 1);
    let c = t.screen.commands();
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].exit_code, Some(0));
    assert_eq!(c[1].exit_code, Some(1));
    let j = t.screen.snapshot_json(5);
    assert!(j.contains("\"command\":\"echo hi\""), "{j}");
    assert!(j.contains("\"output\":\"hi\""), "{j}");
    assert!(j.contains("\"exit_code\":1"), "{j}");
}

#[test]
fn output_survives_scrolling_into_history() {
    let mut t = Terminal::new(20, 4, 1000);
    let many: String = (1..=30).map(|i| format!("line{i}\r\n")).collect();
    one_command(&mut t, "seq", &many, 0);
    one_command(&mut t, "pwd", "/home\r\n", 0);
    let j = t.screen.snapshot_json(2);
    assert!(j.contains("line1\\nline2") && j.contains("line30"), "history is read, not just the screen: {j}");
    assert!(j.contains("\"output\":\"/home\""), "{j}");
}

#[test]
fn a_running_command_is_marked_running() {
    let mut t = Terminal::new(40, 10, 100);
    run(&mut t, "\x1b]133;A\x07$ \x1b]133;B\x07sleep 9\r\n\x1b]133;C\x07partial");
    let j = t.screen.snapshot_json(1);
    assert!(j.contains("\"running\":true"), "{j}");
    assert!(j.contains("\"exit_code\":null"), "{j}");
    assert!(j.contains("partial"), "{j}");
}

#[test]
fn osc_7_sets_the_working_directory() {
    let mut t = Terminal::new(40, 10, 100);
    run(&mut t, "\x1b]7;file://phone/data/data/com.termux/files/home/my%20dir\x07");
    run(&mut t, "\x1b]133;A\x07");
    let j = t.screen.snapshot_json(1);
    assert!(j.contains("/data/data/com.termux/files/home/my dir"), "{j}");
}

#[test]
fn the_agent_query_is_off_unless_the_host_enables_it() {
    let mut t = Terminal::new(40, 10, 100);
    one_command(&mut t, "ls", "a b\r\n", 0);
    run(&mut t, "\x1b]7770;snapshot\x07");
    assert!(t.screen.take_responses().is_empty(), "no reply by default");
    t.screen.set_agent_api(true);
    run(&mut t, "\x1b]7770;snapshot;1\x1b\\");
    let r = String::from_utf8(t.screen.take_responses()).unwrap();
    assert!(r.starts_with("\x1b]7770;{") && r.ends_with("\x1b\\"), "{r}");
    assert!(r.contains("\"command\":\"ls\""), "{r}");
}

#[test]
fn json_is_valid_for_hostile_text() {
    let mut t = Terminal::new(40, 10, 100);
    one_command(&mut t, "echo \"q\" \\ x", "a\"b\\c\x01\r\n", 0);
    let j = t.screen.snapshot_json(1);
    // every control character is escaped
    assert!(!j.chars().any(|c| (c as u32) < 0x20), "{j:?}");
    // balanced quotes (an even number of unescaped quotes)
    let mut esc = false;
    let mut q = 0;
    for c in j.chars() {
        if esc {
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == '"' {
            q += 1;
        }
    }
    assert_eq!(q % 2, 0, "{j}");
}

#[test]
fn replies_stay_under_the_pty_cap() {
    let mut t = Terminal::new(200, 50, 10000);
    t.screen.set_agent_api(true);
    let big = "x".repeat(150) + "\r\n";
    for _ in 0..40 {
        one_command(&mut t, "cat big", &big.repeat(100), 0);
    }
    run(&mut t, "\x1b]7770;snapshot;40\x07");
    let r = t.screen.take_responses();
    assert!(!r.is_empty() && r.len() <= 49 * 1024, "{}", r.len());
}

#[test]
fn full_screen_programs_make_no_marks() {
    let mut t = Terminal::new(40, 10, 100);
    run(&mut t, "\x1b[?1049h\x1b]133;A\x07\x1b[?1049l");
    assert!(t.screen.commands().is_empty());
}

#[test]
fn an_empty_prompt_is_not_a_command() {
    let mut t = Terminal::new(40, 10, 100);
    one_command(&mut t, "true", "", 0);
    // the user presses Enter on an empty prompt: D reports the old status, but nothing ran
    run(&mut t, "\x1b]133;A\x07$ \x1b]133;B\x07\r\n\x1b]133;D;0\x07");
    let j = t.screen.snapshot_json(5);
    assert_eq!(j.matches("\"id\":").count(), 1, "{j}");
}

fn outputs(t: &Terminal) -> Vec<(String, String)> {
    let j = t.screen.snapshot_json(10);
    let mut v = Vec::new();
    let mut rest = j.as_str();
    while let Some(i) = rest.find("\"command\":\"") {
        rest = &rest[i + 11..];
        let cmd = rest[..rest.find('"').unwrap()].to_string();
        let o = rest.find("\"output\":\"").unwrap() + 10;
        let out = rest[o..o + rest[o..].find("\",\"output_truncated").unwrap()].to_string();
        v.push((cmd, out));
    }
    v
}

#[test]
fn marks_follow_the_text_when_a_resize_re_wraps_lines() {
    let mut t = Terminal::new(40, 6, 1000);
    let long = format!("{}\r\n{}\r\n", "a".repeat(55), "b".repeat(55));
    one_command(&mut t, "first", &long, 0);
    one_command(&mut t, "second", "short\r\n", 0);
    one_command(&mut t, "third", &long, 0);
    let before = outputs(&t);
    assert_eq!(before.len(), 3, "{before:?}");
    for (cols, rows) in [(20, 6), (13, 6), (60, 6), (40, 6), (25, 9)] {
        t.screen.resize(cols, rows);
        let after = outputs(&t);
        // commands that are still in the window keep their own command and output text
        for (cmd, out) in &after {
            let orig = before.iter().find(|(c, _)| c == cmd).unwrap_or_else(|| panic!("{cmd} after {cols}x{rows}: {after:?}"));
            assert_eq!(&orig.1, out, "output of {cmd} after resizing to {cols}x{rows}");
        }
        assert!(after.iter().any(|(c, _)| c == "third"), "the newest command survives {cols}x{rows}: {after:?}");
    }
}

#[test]
fn resizing_does_not_invent_or_lose_a_visible_command() {
    let mut t = Terminal::new(40, 10, 1000);
    one_command(&mut t, "echo x", "x\r\n", 0);
    t.screen.resize(10, 10);
    t.screen.resize(40, 10);
    let o = outputs(&t);
    assert_eq!(o, vec![("echo x".to_string(), "x".to_string())]);
}
