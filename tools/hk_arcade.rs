//! Native Linux x86_64 Wayland free arcade game for HashKineticOS.
#![no_std]
#![no_main]
use core::arch::asm;

fn call(n: usize, a: usize, b: usize, c: usize) -> usize {
    let v: usize;
    unsafe {
        asm!("syscall", inlateout("rax") n=>v, in("rdi") a, in("rsi") b,
             in("rdx") c, lateout("rcx") _, lateout("r11") _);
    }
    if (v as isize) < 0 { exit(n) }
    v
}
fn exit(code: usize) -> ! {
    unsafe { asm!("syscall", in("rax") 231usize, in("rdi") code, options(noreturn)); }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { exit(99) }

fn request(fd: usize, id: u32, op: u32, words: &[u32], pass: Option<usize>) {
    let mut packet = [0u32; 24];
    let size = (words.len() + 2) * 4;
    packet[0] = id;
    packet[1] = (size as u32) << 16 | op;
    for (i, w) in words.iter().enumerate() { packet[i + 2] = *w; }
    let iov = [packet.as_ptr() as usize, size];
    let rights = [20usize, 1usize | (1usize << 32), pass.unwrap_or(0)];
    let msg = [0usize, 0, iov.as_ptr() as usize, 1, rights.as_ptr() as usize, if pass.is_some() { 24 } else { 0 }, 0];
    if call(46, fd, msg.as_ptr() as usize, 0) != size { exit(102); }
}

fn bind(fd: usize, global: u32, interface: &[u8], id: u32) {
    let mut data = [0u32; 16];
    data[0] = global;
    data[1] = interface.len() as u32 + 1;
    for (i, b) in interface.iter().enumerate() { data[2 + i / 4] |= (*b as u32) << ((i % 4) * 8); }
    let v = 2 + (interface.len() + 4) / 4;
    data[v] = 1;
    data[v + 1] = id;
    request(fd, 2, 0, &data[..v + 2], None);
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    let fd = call(41, 1, 1, 0); // AF_UNIX, SOCK_STREAM
    let mut addr = [0u8; 110];
    addr[0] = 1;
    let sock = b"/tmp/wayland-0";
    addr[2..2 + sock.len()].copy_from_slice(sock);
    let _ = call(42, fd, addr.as_ptr() as usize, 2 + sock.len());

    request(fd, 1, 1, &[2], None); // wl_display.get_registry -> id 2
    bind(fd, 1, b"wl_compositor", 3);
    bind(fd, 2, b"wl_shm", 4);
    bind(fd, 3, b"xdg_wm_base", 5);

    request(fd, 3, 0, &[6], None); // create_surface -> 6
    request(fd, 5, 2, &[7, 6], None); // get_xdg_surface -> 7
    request(fd, 7, 1, &[8], None); // get_toplevel -> 8
    request(fd, 6, 6, &[], None); // commit

    let memfd = call(319, b"hk_arcade\0".as_ptr() as usize, 0, 0);
    let (w, h) = (320usize, 240usize);
    let sz = w * h * 4;
    let _ = call(77, memfd, sz, 0); // ftruncate
    let ptr = unsafe {
        let v: usize;
        asm!("syscall", inlateout("rax") 9usize=>v, in("rdi") 0usize, in("rsi") sz, in("rdx") 3usize, in("r10") 1usize, in("r8") memfd, in("r9") 0usize, lateout("rcx") _, lateout("r11") _);
        v as *mut u32
    };
    for y in 0..h {
        for x in 0..w {
            let color = if y < 28 { 0xFF1E293Bu32 }
                else if y > 210 && (x >= 110 && x <= 210) { 0xFF38BDF8u32 }
                else if (x / 32 + y / 24) % 2 == 0 && y < 110 { 0xFFF43F5Eu32 }
                else if y < 110 { 0xFF22C55Eu32 }
                else { 0xFF0F172Au32 };
            unsafe { *ptr.add(y * w + x) = color; }
        }
    }
    request(fd, 4, 0, &[9, sz as u32], Some(memfd)); // create_pool -> 9
    request(fd, 9, 0, &[10, 0, w as u32, h as u32, (w * 4) as u32, 0], None); // create_buffer -> 10
    request(fd, 6, 1, &[10, 0, 0], None); // attach
    request(fd, 6, 6, &[], None); // commit
    let _ = call(35, [0usize, 200_000_000].as_ptr() as usize, 0, 0);
    exit(0);
}
