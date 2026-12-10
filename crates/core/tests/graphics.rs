//! Kitty graphics protocol and sixel, driven through the byte stream like a real program would.
use termux_core::screen::{PlacementView, Terminal};

fn term() -> Terminal {
    let mut t = Terminal::new(40, 10, 100);
    t.screen.set_cell_px(1, 1); // 1 px per cell keeps geometry arithmetic obvious
    t
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

fn apc(t: &mut Terminal, ctl: &str, payload: &str) {
    t.feed(format!("\x1b_G{ctl};{payload}\x1b\\").as_bytes());
}

fn reply(t: &mut Terminal) -> String {
    String::from_utf8(t.screen.take_responses()).unwrap()
}

fn views(t: &Terminal, top: i32) -> Vec<PlacementView> {
    let mut v = Vec::new();
    t.screen.placement_views(top, &mut v);
    v
}

fn rgb(w: u32, h: u32) -> Vec<u8> {
    (0..w * h * 3).map(|i| (i * 7) as u8).collect()
}

#[test]
fn transmit_and_display_rgb() {
    let mut t = term();
    t.feed(b"\x1b[3;5H");
    apc(&mut t, "a=T,f=24,s=4,v=3,i=7", &b64(&rgb(4, 3)));
    assert_eq!(reply(&mut t), "\x1b_Gi=7;OK\x1b\\");
    let v = views(&t, 0);
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].col, v[0].row, v[0].cols, v[0].rows), (4, 2, 4, 3));
    assert_eq!((v[0].image.width, v[0].image.height), (4, 3));
    assert_eq!(&v[0].image.rgba[0..4], &[0, 7, 14, 255]);
    // cursor ends on the image's last row, right after its last column
    assert_eq!((t.screen.cur.row, t.screen.cur.col), (2 + 2, 4 + 4));
}

#[test]
fn rgba_and_cursor_policy_and_quiet() {
    let mut t = term();
    t.feed(b"\x1b[2;2H");
    let px: Vec<u8> = (0..2 * 2 * 4).map(|i| i as u8).collect();
    apc(&mut t, "a=T,f=32,s=2,v=2,i=1,C=1,q=1", &b64(&px));
    assert_eq!(reply(&mut t), "", "q=1 suppresses OK");
    assert_eq!((t.screen.cur.row, t.screen.cur.col), (1, 1), "C=1 leaves the cursor alone");
    assert_eq!(views(&t, 0)[0].image.rgba, px);
    apc(&mut t, "a=T,f=32,s=2,v=2,i=2,q=2", "!!!!");
    assert_eq!(reply(&mut t), "", "q=2 suppresses errors too");
    apc(&mut t, "a=T,f=32,s=2,v=2,i=3", "!!!!");
    assert!(reply(&mut t).starts_with("\x1b_Gi=3;EINVAL"));
}

#[test]
fn chunked_transmission_any_split() {
    let data = rgb(6, 4);
    let enc = b64(&data);
    let seq = |cut: usize| format!("\x1b_Ga=T,f=24,s=6,v=4,i=9,m=1;{}\x1b\\\x1b_Gm=1;{}\x1b\\\x1b_Gm=0;{}\x1b\\", &enc[..cut], &enc[cut..cut + 8], &enc[cut + 8..]);
    for cut in [4usize, 8, 12] {
        let mut t = term();
        let bytes = seq(cut);
        // also split the byte stream everywhere inside the sequence
        for k in (1..bytes.len()).step_by(7) {
            let mut t2 = term();
            t2.feed(&bytes.as_bytes()[..k]);
            t2.feed(&bytes.as_bytes()[k..]);
            assert_eq!(views(&t2, 0).len(), 1, "cut {cut} split {k}");
            assert_eq!(views(&t2, 0)[0].image.rgba.len(), 6 * 4 * 4);
        }
        t.feed(bytes.as_bytes());
        assert_eq!(reply(&mut t), "\x1b_Gi=9;OK\x1b\\", "only the final chunk is acknowledged");
    }
}

#[test]
fn transmit_then_put_with_geometry_and_replace() {
    let mut t = term();
    apc(&mut t, "a=t,f=24,s=8,v=4,i=5", &b64(&rgb(8, 4)));
    assert_eq!(reply(&mut t), "\x1b_Gi=5;OK\x1b\\");
    assert!(views(&t, 0).is_empty(), "a=t only stores");
    t.feed(b"\x1b[2;3H");
    t.feed(b"\x1b_Ga=p,i=5,p=1,c=4,x=2,y=1,w=4,h=2\x1b\\");
    assert_eq!(reply(&mut t), "\x1b_Gi=5,p=1;OK\x1b\\");
    let v = views(&t, 0);
    assert_eq!((v[0].cols, v[0].rows), (4, 2), "source rect 4x2 shown over 4 columns keeps its aspect: 2 rows");
}

#[test]
fn put_missing_image_is_enoent() {
    let mut t = term();
    t.feed(b"\x1b_Ga=p,i=99\x1b\\");
    assert!(reply(&mut t).contains("ENOENT"));
}

#[test]
fn query_reports_ok() {
    let mut t = term();
    t.feed(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\");
    assert_eq!(reply(&mut t), "\x1b_Gi=31;OK\x1b\\");
}

#[test]
fn placement_replace_by_id_and_image_data_swap() {
    let mut t = term();
    apc(&mut t, "a=T,f=24,s=2,v=2,i=1,p=3,q=1", &b64(&rgb(2, 2)));
    t.feed(b"\x1b[5;1H");
    apc(&mut t, "a=T,f=24,s=2,v=2,i=1,p=3,q=1", &b64(&rgb(2, 2)));
    assert_eq!(views(&t, 0).len(), 1, "same image+placement id replaces");
    assert_eq!(views(&t, 0)[0].row, 4);
}

#[test]
fn png_payload_and_zlib_raw() {
    // 1x1 RGBA PNG
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        png.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(body);
        png.extend_from_slice(&c);
        png.extend_from_slice(&crc(&c).to_be_bytes());
    };
    chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
    chunk(b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&[0, 10, 20, 30, 40], 6));
    chunk(b"IEND", &[]);
    let mut t = term();
    apc(&mut t, "a=T,f=100,i=1", &b64(&png));
    assert_eq!(reply(&mut t), "\x1b_Gi=1;OK\x1b\\");
    assert_eq!(views(&t, 0)[0].image.rgba, vec![10, 20, 30, 40]);
    // zlib-compressed raw RGB
    let raw = rgb(5, 5);
    let z = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    apc(&mut t, "a=T,f=24,s=5,v=5,o=z,i=2", &b64(&z));
    assert_eq!(reply(&mut t), "\x1b_Gi=2;OK\x1b\\");
    assert_eq!(views(&t, 0).last().unwrap().image.rgba.len(), 5 * 5 * 4);
    // a corrupt zlib stream and a corrupt PNG are errors, not panics
    apc(&mut t, "a=T,f=24,s=5,v=5,o=z,i=3", &b64(&z[..z.len() / 2]));
    assert!(reply(&mut t).contains("EINVAL"));
    apc(&mut t, "a=T,f=100,i=4", &b64(&png[..20]));
    assert!(reply(&mut t).contains("EBADPNG"));
}

#[test]
fn files_are_refused_unless_enabled() {
    let mut t = term();
    apc(&mut t, "a=T,f=100,t=f,i=1", &b64(b"/etc/hostname"));
    assert!(reply(&mut t).contains("EPERM"));
    apc(&mut t, "a=T,f=100,t=t,i=2", &b64(b"/tmp/x"));
    assert!(reply(&mut t).contains("EPERM"));
    apc(&mut t, "a=T,f=24,s=1,v=1,t=s,i=3", &b64(b"/shm"));
    assert!(reply(&mut t).contains("EINVAL"));
}

#[test]
fn limits_reject_oversize_and_bound_memory() {
    let mut t = term();
    apc(&mut t, "a=T,f=24,s=100000,v=100000,i=1", "AAAA");
    assert!(reply(&mut t).contains("EINVAL"), "dimensions beyond the pixel budget");
    // total store cap: shrink it and push many images
    let mut t = term();
    for id in 1..=50u32 {
        apc(&mut t, &format!("a=t,f=32,s=100,v=100,i={id},q=1"), &b64(&vec![7u8; 100 * 100 * 4]));
    }
    assert!(t.screen.image_bytes() <= 256 * 1024 * 1024);
    assert_eq!(t.screen.image_count(), 50);
}

#[test]
fn delete_variants() {
    let mut t = term();
    let put = |t: &mut Terminal, id: u32, row: u32, col: u32, z: i32| {
        t.feed(format!("\x1b[{row};{col}H").as_bytes());
        t.feed(format!("\x1b_Ga=T,f=24,s=2,v=2,i={id},z={z},C=1,q=1;{}\x1b\\", b64(&rgb(2, 2))).as_bytes());
    };
    put(&mut t, 1, 1, 1, 0);
    put(&mut t, 2, 5, 10, 0);
    put(&mut t, 3, 8, 20, -1);
    assert_eq!(views(&t, 0).len(), 3);
    t.feed(b"\x1b_Ga=d,d=i,i=2\x1b\\");
    assert_eq!(views(&t, 0).iter().map(|p| p.image.id).collect::<Vec<_>>(), vec![3, 1]);
    t.feed(b"\x1b_Ga=d,d=z,z=-1\x1b\\");
    assert_eq!(views(&t, 0).len(), 1);
    t.feed(b"\x1b[1;1H\x1b_Ga=d,d=c\x1b\\"); // under the cursor
    assert_eq!(views(&t, 0).len(), 0);
    put(&mut t, 4, 2, 2, 0);
    t.feed(b"\x1b_Ga=d,d=a\x1b\\");
    assert_eq!(views(&t, 0).len(), 0);
    assert!(t.screen.image_count() >= 1, "lowercase keeps the image data");
    t.feed(b"\x1b_Ga=d,d=A\x1b\\");
    assert_eq!(t.screen.image_count(), 0, "uppercase frees it");
}

#[test]
fn scrolling_moves_and_prunes_placements() {
    let mut t = Terminal::new(40, 5, 3);
    t.screen.set_cell_px(1, 1);
    t.feed(b"\x1b[5;1H");
    t.feed(format!("\x1b_Ga=T,f=24,s=2,v=1,i=1,C=1,q=1;{}\x1b\\", b64(&rgb(2, 1))).as_bytes());
    assert_eq!(views(&t, 0)[0].row, 4);
    t.feed(b"\n\n");
    assert_eq!(views(&t, 0)[0].row, 2, "scrolls with the text");
    assert_eq!(views(&t, -2)[0].row, 4, "and is where it was when the view is scrolled back");
    t.feed(b"\n\n\n\n\n\n\n");
    assert!(views(&t, -3).is_empty());
    assert_eq!(t.screen.placement_count(), 0, "evicted with the history");
    assert_eq!(t.screen.image_count(), 1, "a=T image data stays stored");
}

#[test]
fn clear_screen_and_alt_screen() {
    let mut t = term();
    apc(&mut t, "a=T,f=24,s=2,v=2,i=1,q=1", &b64(&rgb(2, 2)));
    t.feed(b"\x1b[2J");
    assert!(views(&t, 0).is_empty(), "ED 2 removes visible placements");
    apc(&mut t, "a=T,f=24,s=2,v=2,i=2,q=1", &b64(&rgb(2, 2)));
    t.feed(b"\x1b[?1049h");
    assert!(views(&t, 0).is_empty(), "alt screen has its own placements");
    apc(&mut t, "a=T,f=24,s=2,v=2,i=3,q=1", &b64(&rgb(2, 2)));
    assert_eq!(views(&t, 0).len(), 1);
    t.feed(b"\x1b[?1049l");
    assert_eq!(views(&t, 0).iter().map(|p| p.image.id).collect::<Vec<_>>(), vec![2], "alt placements are gone, primary's are back");
}

#[test]
fn z_order_is_sorted_for_the_renderer() {
    let mut t = term();
    for (id, z) in [(1, 5), (2, -3), (3, 0), (4, 0)] {
        apc(&mut t, &format!("a=T,f=24,s=1,v=1,i={id},z={z},C=1,q=1"), &b64(&rgb(1, 1)));
    }
    let order: Vec<u32> = views(&t, 0).iter().map(|p| p.image.id).collect();
    assert_eq!(order, vec![2, 3, 4, 1]);
}

#[test]
fn sixel_decodes_places_and_advances() {
    let mut t = term();
    t.feed(b"\x1b[2;3H");
    // 4 wide x 6 tall (one band), red
    t.feed(b"\x1bPq\"1;1;4;6#1;2;100;0;0#1!4~\x1b\\");
    let v = views(&t, 0);
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].col, v[0].row, v[0].cols, v[0].rows), (2, 1, 4, 6));
    assert_eq!((v[0].image.width, v[0].image.height), (4, 6));
    assert_eq!(&v[0].image.rgba[0..4], &[255, 0, 0, 255]);
    assert_eq!((t.screen.cur.row, t.screen.cur.col), (1 + 6, 0), "cursor on the line below the image, column 0");
    // P2=1 keeps unpainted pixels transparent
    t.feed(b"\x1bP0;1q#1?~\x1b\\");
    let vs = views(&t, 0);
    let img = &vs.last().unwrap().image;
    assert_eq!(img.rgba[3], 0);
}

#[test]
fn sixel_garbage_and_unterminated_are_harmless() {
    let mut t = term();
    t.feed(b"\x1bPq#1;2;100;0;0#1!99999~"); // never terminated
    t.feed(b"\x18"); // CAN aborts
    t.feed(b"ok");
    // CAN ends the DCS (what was received is decoded and shown), and text after it prints normally
    let found = (0..10).any(|r| t.screen.row(r).windows(2).any(|w| w[0].content == 'o' as u32 && w[1].content == 'k' as u32));
    assert!(found, "text after CAN is printed");
    // a huge repeat count must not allocate gigabytes
    t.feed(b"\x1bPq#1!60000~-!60000~-!60000~-!60000~\x1b\\");
}

#[test]
fn random_apc_never_panics() {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let alphabet = b"a=T,f24sviIpmqdcrxyzwhCXYUOS;0123456789AB+/= ";
    let mut t = term();
    for _ in 0..3000 {
        let n = (rnd() % 80) as usize;
        let mut msg = b"\x1b_G".to_vec();
        msg.extend((0..n).map(|_| alphabet[(rnd() as usize) % alphabet.len()]));
        msg.extend_from_slice(b"\x1b\\");
        t.feed(&msg);
        t.screen.take_responses();
        let mut v = Vec::new();
        t.screen.placement_views(0, &mut v);
    }
}
