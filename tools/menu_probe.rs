#![no_std]
#![no_main]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { ExitProcess(90) }
}
#[link(name = "advapi32")]
extern "system" {
    fn GetSidSubAuthorityCount(s: usize) -> *const u8;
    fn GetSidSubAuthority(s: usize, index: u32) -> *const u32;
    fn ConvertStringSidToSidA(s: *const u8, out: *mut usize) -> i32;
    fn ConvertSidToStringSidA(s: usize, out: *mut usize) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCommandLineA() -> *const u8;
    fn GetCurrentDirectoryA(cap: u32, buf: *mut u8) -> u32;
    fn GetExitCodeProcess(h: usize, out: *mut u32) -> i32;
    fn FindFirstChangeNotificationA(path: *const u8, tree: i32, filter: u32) -> usize;
    fn FindNextChangeNotification(h: usize) -> i32;
    fn FindCloseChangeNotification(h: usize) -> i32;
    fn WaitForSingleObject(h: usize, ms: u32) -> u32;
    fn WaitForMultipleObjects(n: u32, h: *const usize, all: i32, ms: u32) -> u32;
    fn CreateFileA(
        path: *const u8,
        access: u32,
        share: u32,
        security: usize,
        mode: u32,
        attrs: u32,
        template: usize,
    ) -> usize;
    fn CloseHandle(h: usize) -> i32;
    fn GetFileAttributesA(path: *const u8) -> u32;
    fn SetFileAttributesA(path: *const u8, attrs: u32) -> i32;
    fn DeleteFileA(path: *const u8) -> i32;
    fn GetNumberFormatW(
        locale: u32,
        flags: u32,
        value: *const u16,
        fmt: usize,
        out: *mut u16,
        len: i32,
    ) -> i32;
    fn LocalFree(h: usize) -> usize;
    fn ExitProcess(code: u32) -> !;
}
type Layer = extern "system" fn(usize, u32, usize, usize, usize, usize) -> isize;
#[link(name = "comctl32")]
extern "system" {
    fn ImageList_GetIconSize(h: usize, x: *mut i32, y: *mut i32) -> i32;
    fn ImageList_Create(x: i32, y: i32, flags: u32, initial: i32, grow: i32) -> usize;
    fn ImageList_ReplaceIcon(h: usize, index: i32, icon: usize) -> i32;
    fn ImageList_GetImageCount(h: usize) -> i32;
    fn ImageList_Destroy(h: usize) -> i32;
    fn SetWindowSubclass(h: usize, cb: Layer, id: usize, data: usize) -> i32;
    fn GetWindowSubclass(h: usize, cb: Layer, id: usize, data: *mut usize) -> i32;
    fn RemoveWindowSubclass(h: usize, cb: Layer, id: usize) -> i32;
    fn DefSubclassProc(h: usize, m: u32, w: usize, l: usize) -> isize;
}
extern "system" fn layer(h: usize, m: u32, w: usize, l: usize, id: usize, data: usize) -> isize {
    unsafe {
        if m == 0x8010 {
            if id == 1 {
                return data as isize;
            }
            if RemoveWindowSubclass(h, layer, id) == 0 {
                ExitProcess(19)
            }
            return DefSubclassProc(h, m, w, l) * 10 + data as isize;
        }
        DefSubclassProc(h, m, w, l)
    }
}
#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteExA(info: *mut usize) -> i32;
    fn SHGetFileInfoW(path: *const u16, attrs: u32, info: *mut u64, size: u32, flags: u32)
        -> usize;
}
#[link(name = "user32")]
extern "system" {
    fn RegisterWindowMessageA(name: *const u8) -> u32;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn IsChild(parent: usize, child: usize) -> i32;
    fn GetWindowPlacement(h: usize, p: *mut i32) -> i32;
    fn SetWindowPlacement(h: usize, p: *const i32) -> i32;
    fn CheckDlgButton(parent: usize, id: i32, value: u32) -> i32;
    fn IsDlgButtonChecked(parent: usize, id: i32) -> u32;
    fn EnableWindow(h: usize, enabled: i32) -> i32;
    fn IsWindowEnabled(h: usize) -> i32;
    fn SendMessageA(h: usize, m: u32, w: usize, l: usize) -> isize;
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
        inst: usize,
        param: usize,
    ) -> usize;
    fn DialogBoxIndirectParamW(
        inst: usize,
        ptr: *const u16,
        owner: usize,
        proc: extern "system" fn(usize, u32, usize, usize) -> isize,
        data: usize,
    ) -> isize;
    fn MapWindowPoints(src: usize, dst: usize, xy: *mut i32, n: u32) -> i32;
    fn IsDialogMessageW(h: usize, msg: *const u64) -> i32;
    fn EndDialog(h: usize, result: isize) -> i32;
    fn GetWindow(h: usize, cmd: u32) -> usize;
    fn GetDlgItem(h: usize, id: i32) -> usize;
    fn CreateMenu() -> usize;
    fn CreatePopupMenu() -> usize;
    fn AppendMenuA(menu: usize, flags: u32, id: usize, text: *const u8) -> i32;
    fn GetMenu(h: usize) -> usize;
    fn SetMenu(h: usize, m: usize) -> i32;
    fn GetSubMenu(m: usize, i: i32) -> usize;
    fn GetMenuItemCount(m: usize) -> i32;
    fn GetMenuItemID(m: usize, i: i32) -> u32;
    fn CheckMenuItem(m: usize, id: u32, flags: u32) -> u32;
    fn EnableMenuItem(m: usize, id: u32, flags: u32) -> u32;
    fn GetMenuState(m: usize, id: u32, flags: u32) -> u32;
    fn DrawMenuBar(h: usize) -> i32;
    fn RemoveMenu(m: usize, id: u32, flags: u32) -> i32;
    fn DestroyMenu(m: usize) -> i32;
    fn IsMenu(m: usize) -> i32;
    fn DestroyWindow(h: usize) -> i32;
}
extern "system" fn dialog(h: usize, msg: u32, _wp: usize, lp: usize) -> isize {
    if msg == 0x110 {
        unsafe {
            if lp != 123 || GetDlgItem(h, 42) == 0 || GetWindow(h, 5) != GetDlgItem(h, 42) {
                ExitProcess(10)
            }
            let mut points = [0, 0, 10, 12];
            let child = GetDlgItem(h, 42);
            if MapWindowPoints(child, h, points.as_mut_ptr(), 2) != 0x80008
                || points != [8, 8, 18, 20]
            {
                ExitProcess(14)
            }
            if IsDialogMessageW(h, [h as u64, 0x100, 9, 0, 0, 0].as_ptr()) == 0 {
                ExitProcess(13)
            }
            if EndDialog(h, 77) == 0 {
                ExitProcess(11)
            }
        }
    }
    1
}
#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    unsafe {
        let cmd = GetCommandLineA();
        let mut dir = [0u8; 32];
        let len = GetCurrentDirectoryA(32, dir.as_mut_ptr());
        let mut child = false;
        for i in 0..256 {
            if *cmd.add(i) == 0 {
                break;
            }
            if *cmd.add(i) == b'@' {
                child = true;
                break;
            }
        }
        if child {
            if len != 11 || dir[3] != b't' || dir[10] != b's' {
                ExitProcess(35)
            }
            ExitProcess(42)
        }
        if len != 12 || dir[3] != b'h' {
            ExitProcess(36)
        }
        static mut INFO_SHELL: [usize; 14] = [0; 14];
        let launch = &mut *core::ptr::addr_of_mut!(INFO_SHELL);
        launch[0] = 112 | (0x40 << 32);
        launch[3] = b"MENU.EXE\0".as_ptr() as usize;
        launch[4] = b"@child\0".as_ptr() as usize;
        launch[5] = b"C:\\tmp\\apps\0".as_ptr() as usize;
        launch[6] = 1;
        let mut code = 0;
        if ShellExecuteExA(launch.as_mut_ptr()) == 0
            || launch[13] == 0
            || WaitForSingleObject(launch[13], 10000) != 0
            || GetExitCodeProcess(launch[13], &mut code) == 0
            || code != 42
            || CloseHandle(launch[13]) == 0
        {
            ExitProcess(37)
        }
        let mut sid = 0;
        let mut text = 0;
        let value = b"S-1-5-32-544\0";
        if ConvertStringSidToSidA(value.as_ptr(), &mut sid) == 0
            || sid == 0
            || GetSidSubAuthorityCount(sid) as usize != sid + 1
            || *GetSidSubAuthorityCount(sid) != 2
            || GetSidSubAuthority(sid, 1) as usize != sid + 12
            || *GetSidSubAuthority(sid, 1) != 544
            || ConvertSidToStringSidA(sid, &mut text) == 0
            || text == 0
        {
            ExitProcess(28)
        }
        for i in 0..value.len() {
            if *(text as *const u8).add(i) != value[i] {
                ExitProcess(29)
            }
        }
        if LocalFree(text) != 0 || LocalFree(sid) != 0 {
            ExitProcess(30)
        }
        let watch = FindFirstChangeNotificationA(b".\0".as_ptr(), 0, 1);
        if watch == usize::MAX || WaitForSingleObject(watch, 0) != 258 {
            ExitProcess(24)
        }
        let path = b"hkos-watch-probe.tmp\0".as_ptr();
        let file = CreateFileA(path, 0x40000000, 0, 0, 1, 128, 0);
        if file == usize::MAX || CloseHandle(file) == 0 {
            ExitProcess(25)
        }
        if WaitForMultipleObjects(1, &watch, 0, 0) != 0
            || WaitForSingleObject(watch, 0) != 0
            || FindNextChangeNotification(watch) == 0
            || WaitForSingleObject(watch, 0) != 258
        {
            ExitProcess(26)
        }
        if SetFileAttributesA(path, 0x22) == 0
            || GetFileAttributesA(path) != 0x22
            || GetFileAttributesA(b"\\\\?\\C:\\home\\user\\hkos-watch-probe.tmp\0".as_ptr()) != 0x22
            || SetFileAttributesA(path, 0x80) == 0
            || GetFileAttributesA(path) != 0x80
        {
            ExitProcess(33)
        }
        if DeleteFileA(path) == 0
            || WaitForSingleObject(watch, 0) != 0
            || FindCloseChangeNotification(watch) == 0
            || FindNextChangeNotification(watch) != 0
        {
            ExitProcess(27)
        }
        let mut number = [0u16; 10];
        if GetNumberFormatW(
            0x409,
            0,
            [57, 57, 57, 46, 57, 57, 57, 0].as_ptr(),
            0,
            number.as_mut_ptr(),
            10,
        ) != 9
            || number[0] != 49
            || number[1] != 44
            || number[5] != 46
            || number[7] != 48
        {
            ExitProcess(23)
        }
        static mut INFO: [u64; 87] = [0; 87];
        let info = &mut *core::ptr::addr_of_mut!(INFO);
        let path = [97, 46, 114, 97, 114, 0];
        let icons = SHGetFileInfoW(path.as_ptr(), 128, info.as_mut_ptr(), 696, 0x4711);
        let (mut x, mut y) = (0, 0);
        if icons == 0
            || info[0] == 0
            || info[2] as u16 != 97
            || info[67] as u16 != 82
            || ImageList_GetIconSize(icons, &mut x, &mut y) == 0
            || (x, y) != (16, 16)
        {
            ExitProcess(21)
        }
        let list = ImageList_Create(16, 16, 32, 1, 1);
        if list == 0
            || ImageList_ReplaceIcon(list, -1, info[0] as usize) != 0
            || ImageList_GetImageCount(list) != 1
            || ImageList_Destroy(list) == 0
        {
            ExitProcess(22)
        }
        let bar = CreateMenu();
        let sub = CreatePopupMenu();
        if bar == 0 || sub == 0 || bar == sub {
            ExitProcess(1)
        }
        if AppendMenuA(sub, 0, 42, b"&Open\0".as_ptr()) == 0
            || AppendMenuA(bar, 16, sub, b"&File\0".as_ptr()) == 0
        {
            ExitProcess(2)
        }
        let h = CreateWindowExA(
            0,
            b"STATIC\0".as_ptr(),
            b"Menu test\0".as_ptr(),
            0x10000000,
            0,
            0,
            320,
            200,
            0,
            bar,
            0,
            0,
        );
        if h == 0 || GetMenu(h) != bar || GetSubMenu(bar, 0) != sub {
            ExitProcess(3)
        }
        if GetMenuItemCount(sub) != 1 || GetMenuItemID(sub, 0) != 42 {
            ExitProcess(4)
        }
        if CheckMenuItem(bar, 42, 8) != 0
            || EnableMenuItem(sub, 42, 1) != 0
            || GetMenuState(sub, 42, 0) != 9
        {
            ExitProcess(5)
        }
        if DrawMenuBar(h) == 0 || SetMenu(h, 0) == 0 || GetMenu(h) != 0 {
            ExitProcess(6)
        }
        if RemoveMenu(bar, 0, 1024) == 0
            || DestroyMenu(bar) == 0
            || IsMenu(sub) == 0
            || IsMenu(bar) != 0
        {
            ExitProcess(7)
        }
        let mut placement = [44, 0, 1, -1, -1, -1, -1, 50, 40, 370, 240];
        if SetWindowPlacement(h, placement.as_ptr()) == 0 {
            ExitProcess(41)
        }
        placement[7] = 0;
        if GetWindowPlacement(h, placement.as_mut_ptr()) == 0
            || placement[7] != 50
            || placement[10] != 240
        {
            ExitProcess(42)
        }
        placement[0] = 4;
        if GetWindowPlacement(h, placement.as_mut_ptr()) != 0 {
            ExitProcess(43)
        }
        let check = CreateWindowExA(
            0,
            b"BUTTON\0".as_ptr(),
            b"Enabled\0".as_ptr(),
            0x50000003,
            0,
            0,
            90,
            20,
            h,
            105,
            0,
            0,
        );
        if check == 0
            || CheckDlgButton(h, 105, 1) == 0
            || IsDlgButtonChecked(h, 105) != 1
            || SendMessageA(check, 0xf0, 0, 0) != 1
        {
            ExitProcess(38)
        }
        EnableWindow(check, 0);
        if IsWindowEnabled(check) != 0 || EnableWindow(check, 1) == 0 {
            ExitProcess(39)
        }
        SendMessageA(check, 0xf5, 0, 0);
        if IsDlgButtonChecked(h, 105) != 0 {
            ExitProcess(40)
        }
        let report = CreateWindowExA(
            0,
            b"SysListView32\0".as_ptr(),
            0 as *const u8,
            0x50000001,
            0,
            0,
            180,
            90,
            h,
            104,
            0,
            0,
        );
        let mut item = [0usize; 6];
        item[0] = 1;
        item[3] = b"sample.bin\0".as_ptr() as usize;
        let mut buf = [0u8; 16];
        if report == 0
            || SendMessageA(report, 0x1007, 0, item.as_ptr() as usize) != 0
            || SendMessageA(report, 0x1004, 0, 0) != 1
        {
            ExitProcess(31)
        }
        SendMessageA(report, 0x201, 1, 6 << 16);
        if SendMessageA(report, 0x1032, 0, 0) != 1
            || SendMessageA(report, 0x100c, usize::MAX, 2) != 0
            || SendMessageA(report, 0x102c, 0, 3) != 3
        {
            ExitProcess(44)
        }
        let mut selection = [0u32; 12];
        selection[4] = 2;
        if SendMessageA(report, 0x102b, usize::MAX, selection.as_ptr() as usize) != 1
            || SendMessageA(report, 0x1032, 0, 0) != 0
        {
            ExitProcess(45)
        }
        item[3] = buf.as_mut_ptr() as usize;
        item[4] = 16;
        if SendMessageA(report, 0x102d, 0, item.as_ptr() as usize) != 10
            || buf[0] != 115
            || buf[9] != 110
            || SendMessageA(report, 0x1008, 0, 0) != 1
            || SendMessageA(report, 0x1004, 0, 0) != 0
        {
            ExitProcess(32)
        }
        let combo = CreateWindowExA(
            0,
            b"COMBOBOX\0".as_ptr(),
            b"\0".as_ptr(),
            0x40000003,
            0,
            0,
            100,
            60,
            h,
            101,
            0,
            0,
        );
        if combo == 0
            || SendMessageA(combo, 0x143, 0, b"Archive\0".as_ptr() as usize) != 0
            || SendMessageA(combo, 0x14e, 0, 0) != 0
            || SendMessageA(combo, 0x149, 0, 0) != 7
            || SendMessageA(combo, 0x151, 0, 123) != 0
            || SendMessageA(combo, 0x150, 0, 0) != 123
        {
            ExitProcess(15)
        }
        let id = RegisterWindowMessageA(b"HKOS\0".as_ptr());
        if !(0xc000..=0xffff).contains(&id)
            || id != RegisterWindowMessageW([72, 75, 79, 83, 0].as_ptr())
            || IsChild(h, combo) == 0
            || IsChild(combo, h) != 0
        {
            ExitProcess(20)
        }
        let mut data = 0;
        if SetWindowSubclass(combo, layer, 1, 2) == 0
            || SetWindowSubclass(combo, layer, 1, 4) == 0
            || SetWindowSubclass(combo, layer, 2, 7) == 0
            || GetWindowSubclass(combo, layer, 1, &mut data) == 0
            || data != 4
        {
            ExitProcess(16)
        }
        if SendMessageA(combo, 0x8010, 0, 0) != 47
            || SendMessageA(combo, 0x8010, 0, 0) != 4
            || GetWindowSubclass(combo, layer, 2, &mut data) != 0
        {
            ExitProcess(17)
        }
        if SendMessageA(combo, 0x149, 0, 0) != 7 || RemoveWindowSubclass(combo, layer, 1) == 0 {
            ExitProcess(18)
        }
        if DestroyMenu(sub) == 0 || DestroyWindow(h) == 0 {
            ExitProcess(8)
        }
        let template: [u16; 25] = [
            0, 0, 0, 0, 1, 0, 0, 120, 60, 0, 0, 0, 0, 0x5001, 0, 0, 4, 4, 40, 12, 42, 65535, 128,
            0, 0,
        ];
        if DialogBoxIndirectParamW(0, template.as_ptr(), 0, dialog, 123) != 77 {
            ExitProcess(12)
        }
        ExitProcess(0)
    }
}
