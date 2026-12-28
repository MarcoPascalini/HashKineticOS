#![no_std]
#![no_main]
// Standalone Linux x86-64 ABI regression for the disposable FAT16 device.
use core::arch::asm;

fn call(number: i64, a: i64, b: i64, c: i64) -> i64 {
    let result: i64;
    unsafe {
        asm!("syscall", inlateout("rax") number => result, in("rdi") a, in("rsi") b,
             in("rdx") c, out("rcx") _, out("r11") _, options(nostack));
    }
    result
}
fn report(msg: &[u8]) {
    call(1, 1, msg.as_ptr() as i64, msg.len() as i64);
}
fn finish(code: i64) -> ! {
    call(60, code, 0, 0);
    loop { core::hint::spin_loop(); }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { finish(99) }

#[repr(align(4096))]
struct Page([u8;4096]);
static mut TEST_PAGE: Page=Page([0;4096]);
#[no_mangle]
pub extern "C" fn _start() -> ! {
    unsafe {
        let ptr=core::ptr::addr_of_mut!(TEST_PAGE.0).cast::<u8>();
        ptr.write_volatile(65);
        if call(10,ptr as i64,4096,0)!=0 { finish(41); }
        if call(1,1,ptr as i64,1)>=0 { finish(42); }
        if call(10,ptr as i64,4096,3)!=0 || ptr.read_volatile()!=65 { finish(43); }
    }
    report(b"HKOS_PROT_NONE_OK\n");
    let mut scratch = [0u8; 64];
    let base=scratch.as_mut_ptr() as i64;
    if call(149,base,64,0)!=0 || call(150,base,64,0)!=0 { finish(31); }
    if call(149,base,64,0)!=0 || call(152,0,0,0)!=0 { finish(32); }
    if call(149,0,4096,0)>=0 || call(151,2,0,0)!=-38 { finish(33); }
    report(b"HKOS_LINUX_LOCK_OK\n");
    let fd = call(2, b"/mnt/disk1p0/HKPROBE.TXT\0".as_ptr() as i64, 0, 0);
    if fd < 0 { finish(1); }
    let mut buf = [0u8; 10];
    let ptr = buf.as_mut_ptr() as i64;
    if call(0, fd, ptr, 10) != 10 || buf != *b"HKOS-FIRST" { finish(2); }
    report(b"HKOS_LINUX_FD_READY\n");
    for _ in 0..3000 {
        if call(8, fd, 0, 0) != 0 { finish(3); }
        match call(0, fd, ptr, 10) {
            -5 => {
                // Exercise the same descriptor again after the hotplug worker runs.
                let pause = [2i64, 0];
                if call(35, pause.as_ptr() as i64, 0, 0) != 0 { finish(7); }
                if call(0, fd, ptr, 10) != -5 { finish(8); }
                if call(3, fd, 0, 0) != 0 { finish(4); }
                report(b"HKOS_LINUX_FD_EIO\n");
                finish(0);
            }
            10 if buf == *b"HKOS-FIRST" => (),
            _ => finish(5),
        }
        let delay = [0i64, 10_000_000];
        call(35, delay.as_ptr() as i64, 0, 0);
    }
    finish(6)
}
