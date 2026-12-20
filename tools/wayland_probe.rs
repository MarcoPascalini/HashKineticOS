//! Native Linux x86_64 Wayland smoke client for the HKOS protocol fixture.
//! No runtime or compositor linked. Run under the Linux personality.
#![no_std]
#![no_main]
use core::arch::asm;

fn call(n: usize, a: usize, b: usize, c: usize) -> usize {
    let v: usize;
    unsafe {
        asm!("syscall", inlateout("rax") n=>v, in("rdi") a, in("rsi") b,
             in("rdx") c, lateout("rcx") _, lateout("r11") _);
    }
    if (v as isize) < 0 {
        exit(n)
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
fn write(fd: usize, data: &[u8]) {
    if call(1, fd, data.as_ptr() as usize, data.len()) != data.len() {
        exit(101);
    }
}
fn request(fd: usize, id: u32, op: u32, words: &[u32], pass: Option<usize>) {
    let mut packet = [0u32; 24];
    let size = (words.len() + 2) * 4;
    packet[0] = id;
    packet[1] = (size as u32) << 16 | op;
    for (i, w) in words.iter().enumerate() {
        packet[i + 2] = *w;
    }
    let iov = [packet.as_ptr() as usize, size];
    let rights = [20usize, 1usize | (1usize << 32), pass.unwrap_or(0)];
    let msg = [
        0usize,
        0,
        iov.as_ptr() as usize,
        1,
        rights.as_ptr() as usize,
        if pass.is_some() { 24 } else { 0 },
        0,
    ];
    if call(46, fd, msg.as_ptr() as usize, 0) != size {
        exit(102);
    }
}
fn bind(fd: usize, global: u32, interface: &[u8], id: u32) {
    let mut data = [0u32; 16];
    data[0] = global;
    data[1] = interface.len() as u32 + 1;
    for (i, b) in interface.iter().enumerate() {
        data[2 + i / 4] |= (*b as u32) << ((i % 4) * 8);
    }
    let v = 2 + (interface.len() + 4) / 4;
    data[v] = 1;
    data[v + 1] = id;
    request(fd, 2, 0, &data[..v + 2], None);
}
fn read_exact(fd: usize, bytes: &mut [u8]) {
    let mut offset = 0;
    while offset < bytes.len() {
        let n = call(
            0,
            fd,
            bytes[offset..].as_mut_ptr() as usize,
            bytes.len() - offset,
        );
        if n == 0 {
            exit(103)
        }
        offset += n;
    }
}
fn event(fd: usize, target: u32) -> u32 {
    for _ in 0..64 {
        let mut h = [0u8; 8];
        read_exact(fd, &mut h);
        let id = u32::from_le_bytes(h[..4].try_into().unwrap());
        let size = u16::from_le_bytes([h[6], h[7]]) as usize;
        if !(8..=256).contains(&size) {
            exit(104)
        }
        let mut body = [0u8; 248];
        read_exact(fd, &mut body[..size - 8]);
        if id == 1 && h[4] == 0 {
            exit(105)
        }
        if id == target && h[4] == 0 {
            return u32::from_le_bytes(body[..4].try_into().unwrap());
        }
    }
    exit(106)
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let fd = call(41, 1, 1, 0);
    let addr = b"\x01\0/run/user/1000/wayland-0\0";
    call(42, fd, addr.as_ptr() as usize, addr.len());
    request(fd, 1, 1, &[2], None);
    bind(fd, 1, b"wl_compositor", 3);
    bind(fd, 2, b"wl_shm", 4);
    bind(fd, 3, b"xdg_wm_base", 5);
    request(fd, 3, 0, &[6], None);
    request(fd, 5, 2, &[7, 6], None);
    request(fd, 7, 1, &[8], None);
    request(fd, 6, 6, &[], None);
    let serial = event(fd, 7);
    request(fd, 7, 4, &[serial], None);
    write(1, b"HKUX_WL_CONFIGURE_OK\n");
    let mem = call(319, b"hkux\0".as_ptr() as usize, 0, 0);
    let mut row = [0u32; 320];
    for y in 0..180 {
        for x in 0..320 {
            row[x] = if (x / 40 + y / 30) % 2 == 0 {
                0x143053
            } else {
                0x29b9c9
            };
        }
        write(mem, unsafe {
            core::slice::from_raw_parts(row.as_ptr() as *const u8, 1280)
        });
    }
    request(fd, 4, 0, &[9, 230400], Some(mem));
    request(fd, 9, 0, &[10, 0, 320, 180, 1280, 1], None);
    request(fd, 6, 1, &[10, 0, 0], None);
    request(fd, 6, 2, &[0, 0, 320, 180], None);
    request(fd, 6, 3, &[11], None);
    request(fd, 6, 6, &[], None);
    event(fd, 11);
    write(1, b"HKUX_WL_FRAME_OK\n");
    let wait = [16u64, 0];
    call(35, wait.as_ptr() as usize, 0, 0);
    request(fd, 6, 1, &[0, 0, 0], None);
    request(fd, 6, 6, &[], None);
    event(fd, 10);
    request(fd, 10, 0, &[], None);
    request(fd, 9, 1, &[], None);
    request(fd, 8, 0, &[], None);
    request(fd, 7, 0, &[], None);
    request(fd, 6, 0, &[], None);
    call(3, mem, 0, 0);
    call(3, fd, 0, 0);
    write(1, b"HKUX_WL_RELEASE_OK\n");
    exit(0)
}
