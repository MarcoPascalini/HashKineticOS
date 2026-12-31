//! Native Linux x86_64 X11 wire-protocol smoke client for HKOS (`HKUX-02-12-E02`).
//! No libc or Xlib linked; speaks little-endian X11R6 over `/tmp/.X11-unix/X0`.
#![no_std]
#![no_main]
use core::arch::asm;

fn call(n: usize, a: usize, b: usize, c: usize) -> usize {
    let v: usize;
    unsafe {
        asm!("syscall", inlateout("rax") n => v, in("rdi") a, in("rsi") b,
             in("rdx") c, lateout("rcx") _, lateout("r11") _);
    }
    if (v as isize) < 0 {
        exit(n);
    }
    v
}

fn exit(code: usize) -> ! {
    unsafe {
        asm!("syscall", in("rax") 231usize, in("rdi") code, options(noreturn));
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    exit(99)
}

fn write_all(fd: usize, mut data: &[u8]) {
    while !data.is_empty() {
        let n = call(1, fd, data.as_ptr() as usize, data.len());
        if n == 0 {
            exit(101);
        }
        data = &data[n..];
    }
}

fn read_exact(fd: usize, mut buf: &mut [u8]) {
    while !buf.is_empty() {
        let n = call(0, fd, buf.as_mut_ptr() as usize, buf.len());
        if n == 0 {
            exit(102);
        }
        buf = &mut buf[n..];
    }
}

fn send_req(fd: usize, opcode: u8, detail: u8, payload: &[u8]) {
    let pad = (4 - (payload.len() & 3)) & 3;
    let total_words = ((4 + payload.len() + pad) / 4) as u16;
    let hdr = [opcode, detail, (total_words & 0xFF) as u8, (total_words >> 8) as u8];
    write_all(fd, &hdr);
    if !payload.is_empty() {
        write_all(fd, payload);
    }
    if pad > 0 {
        let zeros = [0u8; 4];
        write_all(fd, &zeros[..pad]);
    }
}

fn paint_pattern(fd: usize, wid: u32, gc: u32, w: u16, h: u16) {
    // Paint in 10-row bands (max 360 * 10 * 4 = 14400 bytes per PutImage request).
    let mut buf = [0u8; 20 + 360 * 10 * 4];
    let mut y = 0u16;
    while y < h {
        let band_h = if h - y < 10 { h - y } else { 10 };
        buf[0..4].copy_from_slice(&wid.to_le_bytes());
        buf[4..8].copy_from_slice(&gc.to_le_bytes());
        buf[8..10].copy_from_slice(&w.to_le_bytes());
        buf[10..12].copy_from_slice(&band_h.to_le_bytes());
        buf[12..14].copy_from_slice(&0i16.to_le_bytes());
        buf[14..16].copy_from_slice(&(y as i16).to_le_bytes());
        buf[16] = 0; // left-pad
        buf[17] = 24; // depth
        buf[18] = 0;
        buf[19] = 0;
        let mut off = 20usize;
        for row in 0..band_h {
            let py = y + row;
            for px in 0..w {
                let col: u32 = if ((px / 40) + (py / 30)) % 2 == 0 {
                    0x008B_2FC9 // distinct purple
                } else {
                    0x00F5_A623 // distinct amber
                };
                buf[off..off + 4].copy_from_slice(&col.to_le_bytes());
                off += 4;
            }
        }
        send_req(fd, 72, 2, &buf[..off]); // OP_PUT_IMAGE, ZPixmap
        y += band_h;
    }
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // 1. Connect to /tmp/.X11-unix/X0
    let fd = call(41, 1, 1, 0); // socket(AF_UNIX, SOCK_STREAM, 0)
    let addr = b"\x01\0/tmp/.X11-unix/X0\0";
    call(42, fd, addr.as_ptr() as usize, addr.len()); // connect

    // 2. Little-endian X11R6 setup handshake
    let setup = [0x6cu8, 0, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    write_all(fd, &setup);
    let mut hdr = [0u8; 8];
    read_exact(fd, &mut hdr);
    if hdr[0] != 1 {
        exit(103);
    }
    let body_words = u16::from_le_bytes([hdr[6], hdr[7]]) as usize;
    let body_len = body_words * 4;
    if body_len < 32 || body_len > 512 {
        exit(104);
    }
    let mut body = [0u8; 512];
    read_exact(fd, &mut body[..body_len]);
    let res_base = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
    write_all(1, b"HKUX_X11_HANDSHAKE_OK\n");

    let wid = res_base | 1;
    let gc = res_base | 2;
    let root = 1u32;
    let pix = (res_base | 3).to_le_bytes();
    let mut create = [0u8; 12];
    create[..4].copy_from_slice(&pix);
    create[4..8].copy_from_slice(&root.to_le_bytes());
    create[8..].copy_from_slice(&[37, 0, 19, 0]);
    send_req(fd, 53, 24, &create);
    send_req(fd, 14, 0, &pix);
    let mut reply = [0u8; 32];
    read_exact(fd, &mut reply);
    if reply[..4] != [1,24,2,0] || reply[8..12] != root.to_le_bytes()
        || reply[12..20] != [0,0,0,0,37,0,19,0] { exit(115); }
    send_req(fd, 54, 0, &pix);
    send_req(fd, 14, 0, &pix);
    read_exact(fd, &mut reply);
    if reply[..4] != [0,9,4,0] || reply[4..8] != pix || reply[10] != 14 { exit(116); }
    send_req(fd, 14, 0, &[0;8]);
    read_exact(fd, &mut reply);
    if reply[..4] != [0,16,5,0] || reply[10] != 14 { exit(117); }
    write_all(1, b"HKUX_X11_PIXMAP_GEOMETRY_OK\n");

    let visual = 0x21u32;

    // 3. CreateWindow (320x180)
    let mut cw = [0u8; 32];
    cw[0..4].copy_from_slice(&wid.to_le_bytes());
    cw[4..8].copy_from_slice(&root.to_le_bytes());
    cw[8..10].copy_from_slice(&120i16.to_le_bytes());
    cw[10..12].copy_from_slice(&120i16.to_le_bytes());
    cw[12..14].copy_from_slice(&320u16.to_le_bytes());
    cw[14..16].copy_from_slice(&180u16.to_le_bytes());
    cw[16..18].copy_from_slice(&0u16.to_le_bytes());
    cw[18..20].copy_from_slice(&1u16.to_le_bytes()); // InputOutput
    cw[20..24].copy_from_slice(&visual.to_le_bytes());
    // Select KeyPress, Exposure and StructureNotify before mapping.
    cw[24..28].copy_from_slice(&(1u32 << 11).to_le_bytes());
    cw[28..32].copy_from_slice(&(1u32 | (1 << 15) | (1 << 17)).to_le_bytes());
    send_req(fd, 1, 24, &cw);

    // 4. ChangeProperty WM_NAME = "HKOS X11 Probe"
    let title = b"HKOS X11 Probe";
    let mut cp = [0u8; 20 + 14];
    cp[0..4].copy_from_slice(&wid.to_le_bytes());
    cp[4..8].copy_from_slice(&39u32.to_le_bytes()); // WM_NAME
    cp[8..12].copy_from_slice(&31u32.to_le_bytes()); // STRING
    cp[12] = 8;
    cp[16..20].copy_from_slice(&(title.len() as u32).to_le_bytes());
    cp[20..20 + title.len()].copy_from_slice(title);
    send_req(fd, 18, 0, &cp);

    // 5. CreateGC + MapWindow
    let mut gc_req = [0u8; 12];
    gc_req[0..4].copy_from_slice(&gc.to_le_bytes());
    gc_req[4..8].copy_from_slice(&wid.to_le_bytes());
    gc_req[8..12].copy_from_slice(&0u32.to_le_bytes());
    send_req(fd, 55, 0, &gc_req);
    send_req(fd, 8, 0, &wid.to_le_bytes());

    // Wait for MapNotify (19) and Expose (12)
    let mut ev = [0u8; 32];
    let mut got_map = false;
    let mut got_expose = false;
    for _ in 0..8 {
        read_exact(fd, &mut ev);
        if ev[0] == 19 {
            got_map = true;
        } else if ev[0] == 12 {
            got_expose = true;
        }
        if got_map && got_expose {
            break;
        }
    }
    if !got_map || !got_expose {
        exit(105);
    }
    write_all(1, b"HKUX_X11_MAP_OK\n");

    // 6. Paint initial 320x180 pattern via PutImage
    paint_pattern(fd, wid, gc, 320, 180);
    write_all(1, b"HKUX_X11_PAINT_OK\n");

    // 7. Resize via ConfigureWindow to 360x220 and repaint
    let mut cfg = [0u8; 16];
    cfg[0..4].copy_from_slice(&wid.to_le_bytes());
    cfg[4..6].copy_from_slice(&0x000Cu16.to_le_bytes()); // width | height
    cfg[8..12].copy_from_slice(&360u32.to_le_bytes());
    cfg[12..16].copy_from_slice(&220u32.to_le_bytes());
    send_req(fd, 12, 0, &cfg);
    read_exact(fd, &mut ev);
    if ev[0] != 22 {
        exit(106);
    }
    paint_pattern(fd, wid, gc, 360, 220);
    write_all(1, b"HKUX_X11_RESIZE_OK\n");

    // 8. Wait for Escape KeyPress (evdev 1 + 8 = keycode 9) or WM_DELETE_WINDOW ClientMessage (33)
    loop {
        read_exact(fd, &mut ev);
        if (ev[0] == 2 && ev[1] == 9) || ev[0] == 33 {
            break;
        }
    }
    write_all(1, b"HKUX_X11_ESCAPE_OK\n");

    // 9. DestroyWindow + FreeGC + close
    send_req(fd, 4, 0, &wid.to_le_bytes());
    send_req(fd, 60, 0, &gc.to_le_bytes());
    call(3, fd, 0, 0);
    write_all(1, b"HKUX_X11_DESTROY_OK\n");
    exit(0);
}
