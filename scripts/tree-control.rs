#![no_std]
#![no_main]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { ExitProcess(99) }
}
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(c: u32) -> !;
}
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn CreateWindowExA(
        ex: u32,
        class: *const u8,
        title: *const u8,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: usize,
        menu: usize,
        instance: usize,
        param: usize,
    ) -> usize;
    fn SendMessageW(h: usize, msg: u32, wp: usize, lp: usize) -> usize;
    fn DestroyWindow(h: usize) -> i32;
}
#[no_mangle]
pub unsafe extern "system" fn start() -> ! {
    let h = CreateWindowExA(
        0,
        b"SysTreeView32\0".as_ptr(),
        b"Folders\0".as_ptr(),
        0,
        0,
        0,
        300,
        200,
        0,
        0,
        0,
        0,
    );
    if h == 0 {
        ExitProcess(1)
    }
    let name = [65u16, 66, 0];
    let mut item = [
        0xffff0000usize,
        0xffff0002,
        5,
        0,
        0,
        name.as_ptr() as usize,
        0,
        0,
        9876,
    ];
    let root = SendMessageW(h, 0x1132, 0, item.as_ptr() as usize);
    if root == 0 {
        ExitProcess(2)
    }
    item[0] = root;
    let child = SendMessageW(h, 0x1132, 0, item.as_ptr() as usize);
    if child == 0 || SendMessageW(h, 0x1105, 0, 0) != 2 {
        ExitProcess(3)
    }
    if SendMessageW(h, 0x110a, 4, root) != child || SendMessageW(h, 0x110a, 3, child) != root {
        ExitProcess(4)
    }
    if SendMessageW(h, 0x1102, 2, root) == 0
        || SendMessageW(h, 0x110b, 9, child) == 0
        || SendMessageW(h, 0x110a, 9, 0) != child
    {
        ExitProcess(5)
    }
    let mut text = [0u16; 4];
    let mut get = [5usize, child, 0, text.as_mut_ptr() as usize, 4, 0, 0];
    if SendMessageW(h, 0x113e, 0, get.as_mut_ptr() as usize) == 0
        || get[6] != 9876
        || text[0] != 65
        || text[1] != 66
    {
        ExitProcess(6)
    }
    if SendMessageW(h, 0x1101, 0, root) == 0
        || SendMessageW(h, 0x1105, 0, 0) != 0
        || SendMessageW(h, 0x110a, 9, 0) != 0
    {
        ExitProcess(7)
    }
    DestroyWindow(h);
    ExitProcess(0)
}
