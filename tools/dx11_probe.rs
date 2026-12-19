#![no_std]
#![no_main]

mod dx_shader_fixture;
use core::ffi::c_void;
use core::panic::PanicInfo;
use dx_shader_fixture::{PS, VS};

#[link(name = "user32")]
extern "system" {
    fn GetDC(hwnd: *mut c_void) -> *mut c_void;
    fn ReleaseDC(hwnd: *mut c_void, dc: *mut c_void) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn GetPixel(dc: *mut c_void, x: i32, y: i32) -> u32;
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop {}
}

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[link(name = "kernel32")]
extern "system" {
    fn GetStdHandle(nStdHandle: u32) -> *mut c_void;
    fn WriteFile(
        hFile: *mut c_void,
        lpBuffer: *const u8,
        nNumberOfBytesToWrite: u32,
        lpNumberOfBytesWritten: *mut u32,
        lpOverlapped: *mut c_void,
    ) -> i32;
    fn ExitProcess(uExitCode: u32) -> !;
}

#[link(name = "user32")]
extern "system" {
    fn CreateWindowExW(
        dwExStyle: u32,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: u32,
        x: i32,
        y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: *mut c_void,
        hMenu: *mut c_void,
        hInstance: *mut c_void,
        lpParam: *mut c_void,
    ) -> *mut c_void;
}

#[link(name = "dxgi")]
extern "system" {
    fn CreateDXGIFactory1(riid: *const Guid, ppFactory: *mut *mut c_void) -> i32;
}

#[link(name = "d3d11")]
extern "system" {
    fn D3D11CreateDevice(
        pAdapter: *mut c_void,
        DriverType: u32,
        Software: *mut c_void,
        Flags: u32,
        pFeatureLevels: *const u32,
        FeatureLevels: u32,
        SDKVersion: u32,
        ppDevice: *mut *mut c_void,
        pFeatureLevel: *mut u32,
        ppImmediateContext: *mut *mut c_void,
    ) -> i32;
}

#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    unsafe {
        // 1. CreateDXGIFactory1 (IID_IDXGIFactory1 = {770aae78-f26f-4dba-a829-253c83d1b387})
        let iid_factory1 = Guid {
            data1: 0x770aae78,
            data2: 0xf26f,
            data3: 0x4dba,
            data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
        };
        let mut factory: *mut c_void = core::ptr::null_mut();
        let hr_dxgi = CreateDXGIFactory1(&iid_factory1, &mut factory);

        // 2. D3D11CreateDevice (D3D_DRIVER_TYPE_HARDWARE = 1, D3D11_SDK_VERSION = 7)
        let mut device: *mut c_void = core::ptr::null_mut();
        let mut context: *mut c_void = core::ptr::null_mut();
        let mut feature_level: u32 = 0;
        let hr_d3d = D3D11CreateDevice(
            core::ptr::null_mut(),
            1,
            core::ptr::null_mut(),
            0,
            core::ptr::null(),
            0,
            7,
            &mut device,
            &mut feature_level,
            &mut context,
        );

        // 3. CreateWindowExW
        let class_name: [u16; 7] = [
            b'S' as u16,
            b'T' as u16,
            b'A' as u16,
            b'T' as u16,
            b'I' as u16,
            b'C' as u16,
            0,
        ];
        let win_name: [u16; 5] = [b'D' as u16, b'X' as u16, b'1' as u16, b'1' as u16, 0];
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            win_name.as_ptr(),
            0x10000000,
            0,
            0,
            640,
            480,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );

        if hr_dxgi < 0 || factory.is_null() {
            ExitProcess(10);
        }
        if hr_d3d < 0 || device.is_null() || context.is_null() || feature_level == 0 {
            ExitProcess(11);
        }
        if hwnd.is_null() {
            ExitProcess(12);
        }
        type Ptr = *mut c_void;
        let mut desc = [0u64; 9];
        desc[0] = 640 | (480u64 << 32);
        desc[2] = 28;
        desc[3] = 1u64 << 32;
        desc[4] = 0x20u64 << 32;
        desc[5] = 2;
        desc[6] = hwnd as u64;
        desc[7] = 1;
        let mut chain: Ptr = core::ptr::null_mut();
        let create: unsafe extern "system" fn(Ptr, Ptr, *const u64, *mut Ptr) -> i32 =
            core::mem::transmute(*(*(factory as *const *const usize)).add(10));
        if create(factory, device, desc.as_ptr(), &mut chain) < 0 || chain.is_null() {
            ExitProcess(13)
        }
        let vt = *(chain as *const *const usize);
        let present: unsafe extern "system" fn(Ptr, u32, u32) -> i32 =
            core::mem::transmute(*vt.add(8));
        let count: unsafe extern "system" fn(Ptr, *mut u32) -> i32 =
            core::mem::transmute(*vt.add(17));
        if present(chain, 0, 1) < 0 {
            ExitProcess(14)
        }
        let iid = [
            0xf2u8, 0xaa, 0x15, 0x6f, 8, 0xd2, 0x89, 0x4e, 0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3,
            0x4f, 0x9c,
        ];
        let mut texture: Ptr = core::ptr::null_mut();
        let mut view: Ptr = core::ptr::null_mut();
        let buffer: unsafe extern "system" fn(Ptr, u32, *const u8, *mut Ptr) -> i32 =
            core::mem::transmute(*vt.add(9));
        if buffer(chain, 0, iid.as_ptr(), &mut texture) < 0 || texture.is_null() {
            ExitProcess(17)
        }
        let rtv: unsafe extern "system" fn(Ptr, Ptr, Ptr, *mut Ptr) -> i32 =
            core::mem::transmute(*(*(device as *const *const usize)).add(9));
        if rtv(device, texture, core::ptr::null_mut(), &mut view) < 0 || view.is_null() {
            ExitProcess(18)
        }
        let cv = *(context as *const *const usize);
        let clear: unsafe extern "system" fn(Ptr, Ptr, *const f32) =
            core::mem::transmute(*cv.add(50));
        let upload: unsafe extern "system" fn(Ptr, Ptr, u32, *const u32, *const u32, u32, u32) =
            core::mem::transmute(*cv.add(48));
        for n in 1..=3u32 {
            clear(context, view, [0., 0., 1., 1.].as_ptr());
            let pixels = [0xff000000 | n, 0xffffffff, 0, 0xff00ff00, 0xff0000ff];
            upload(
                context,
                texture,
                0,
                [10, 20, 0, 12, 22, 1].as_ptr(),
                pixels.as_ptr(),
                12,
                0,
            );
            if present(chain, 0, 0) < 0 {
                ExitProcess(15)
            }
            let dc = GetDC(hwnd);
            for value in [
                GetPixel(dc, 9, 20),
                GetPixel(dc, 10, 20),
                GetPixel(dc, 10, 21),
                GetPixel(dc, 11, 21),
            ] {
                let mut line = *b"DXCOLOR 00000000\n";
                for i in 0..8 {
                    line[15 - i] = b"0123456789abcdef"[((value >> (4 * i)) & 15) as usize];
                }
                let mut written = 0;
                WriteFile(
                    GetStdHandle(-11i32 as u32),
                    line.as_ptr(),
                    17,
                    &mut written,
                    core::ptr::null_mut(),
                );
            }
            if GetPixel(dc, 9, 20) != 0xff0000 {
                ExitProcess(19)
            }
            if GetPixel(dc, 10, 20) != n {
                ExitProcess(20)
            }
            if GetPixel(dc, 10, 21) != 0xff00 || GetPixel(dc, 11, 21) != 255 {
                ExitProcess(21)
            }
            ReleaseDC(hwnd, dc);
        }
        // HKOS software passthrough layout: float4 position followed by float4 color.
        // Skip a leading vertex and preserve the background outside the viewport.
        static VERTICES: [[f32; 8]; 4] = [
            [0., 0., 0., 1., 0., 0., 0., 1.],
            [-1., 1., 0., 1., 1., 0., 0., 1.],
            [1., 1., 0., 1., 1., 0., 0., 1.],
            [-1., -1., 0., 1., 1., 0., 0., 1.],
        ];
        let create_buffer: unsafe extern "system" fn(
            Ptr,
            *const u32,
            *const usize,
            *mut Ptr,
        ) -> i32 = core::mem::transmute(*(*(device as *const *const usize)).add(3));
        let mut vb: Ptr = core::ptr::null_mut();
        let data = [VERTICES.as_ptr() as usize, 0];
        let bd = [128u32, 1, 1, 0, 0, 0];
        if create_buffer(device, bd.as_ptr(), data.as_ptr(), &mut vb) < 0 || vb.is_null() {
            ExitProcess(43)
        }
        let bv = *(vb as *const *const usize);
        let bdesc: unsafe extern "system" fn(Ptr, *mut u32) = core::mem::transmute(*bv.add(10));
        let mut actual = [0u32; 6];
        bdesc(vb, actual.as_mut_ptr());
        if actual[0] != 128 || actual[1] != 1 || actual[2] != 1 {
            ExitProcess(44)
        }
        let bind: unsafe extern "system" fn(Ptr, u32, u32, *const Ptr, *const u32, *const u32) =
            core::mem::transmute(*cv.add(18));
        let topology: unsafe extern "system" fn(Ptr, u32) = core::mem::transmute(*cv.add(24));
        let targets: unsafe extern "system" fn(Ptr, u32, *const Ptr, Ptr) =
            core::mem::transmute(*cv.add(33));
        let viewport: unsafe extern "system" fn(Ptr, u32, *const f32) =
            core::mem::transmute(*cv.add(44));
        let draw: unsafe extern "system" fn(Ptr, u32, u32) = core::mem::transmute(*cv.add(13));
        let reset: unsafe extern "system" fn(Ptr) = core::mem::transmute(*cv.add(110));
        let flush: unsafe extern "system" fn(Ptr) = core::mem::transmute(*cv.add(111));
        let drop_buffer: unsafe extern "system" fn(Ptr) -> u32 = core::mem::transmute(*bv.add(2));
        bind(context, 0, 1, &vb, &32, &0);
        drop_buffer(vb);
        topology(context, 4);
        targets(context, 1, &view, core::ptr::null_mut());
        viewport(context, 1, [16., 16., 64., 64., 0., 1.].as_ptr());
        clear(context, view, [0., 0., 1., 1.].as_ptr());
        draw(context, 3, 1);
        let indices = [0xffffu16, 0, 1, 2];
        let index_data = [indices.as_ptr() as usize, 0];
        let mut ib: Ptr = core::ptr::null_mut();
        if create_buffer(
            device,
            [8, 1, 2, 0, 0, 0].as_ptr(),
            index_data.as_ptr(),
            &mut ib,
        ) < 0
            || ib.is_null()
        {
            ExitProcess(49)
        }
        let bind_indices: unsafe extern "system" fn(Ptr, Ptr, u32, u32) =
            core::mem::transmute(*cv.add(19));
        let indexed: unsafe extern "system" fn(Ptr, u32, u32, i32) =
            core::mem::transmute(*cv.add(12));
        bind_indices(context, ib, 57, 0);
        drop_buffer(ib);
        viewport(context, 1, [128., 16., 64., 64., 0., 1.].as_ptr());
        indexed(context, 3, 1, 1);
        let map: unsafe extern "system" fn(Ptr, Ptr, u32, u32, u32, *mut usize) -> i32 =
            core::mem::transmute(*cv.add(14));
        let unmap: unsafe extern "system" fn(Ptr, Ptr, u32) = core::mem::transmute(*cv.add(15));
        let copy: unsafe extern "system" fn(Ptr, Ptr, Ptr) = core::mem::transmute(*cv.add(47));
        let mut dynamic: Ptr = core::ptr::null_mut();
        let mut dest: Ptr = core::ptr::null_mut();
        if create_buffer(
            device,
            [128, 2, 1, 0x10000, 0, 0].as_ptr(),
            core::ptr::null(),
            &mut dynamic,
        ) < 0
            || dynamic.is_null()
        {
            ExitProcess(51)
        }
        if create_buffer(
            device,
            [128, 0, 1, 0, 0, 0].as_ptr(),
            core::ptr::null(),
            &mut dest,
        ) < 0
            || dest.is_null()
        {
            ExitProcess(52)
        }
        bind(context, 0, 1, &dynamic, &32, &0);
        let mut mapped = [0usize; 2];
        if map(context, dynamic, 0, 4, 0, mapped.as_mut_ptr()) < 0
            || mapped[0] == 0
            || mapped[1] as u32 != 128
        {
            ExitProcess(53)
        }
        let mut bad = [1usize; 2];
        if map(context, dynamic, 0, 4, 0, bad.as_mut_ptr()) >= 0 || bad[0] != 0 {
            ExitProcess(54)
        }
        for i in 0..32 {
            (mapped[0] as *mut u32)
                .add(i)
                .write_volatile((VERTICES.as_ptr() as *const u32).add(i).read_volatile());
        }
        unmap(context, dynamic, 0);
        if map(context, dynamic, 0, 5, 0, mapped.as_mut_ptr()) < 0 || mapped[0] == 0 {
            ExitProcess(55)
        }
        for i in 1..4 {
            (mapped[0] as *mut u32).add(i * 8 + 4).write_volatile(0);
            (mapped[0] as *mut u32)
                .add(i * 8 + 5)
                .write_volatile(0x3f800000);
        }
        unmap(context, dynamic, 0);
        copy(context, dest, dynamic);
        bind(context, 0, 1, &dest, &32, &0);
        if map(context, dest, 0, 4, 0, bad.as_mut_ptr()) >= 0 {
            ExitProcess(56)
        }
        for i in 1..4u32 {
            let start = i * 32 + 16;
            upload(
                context,
                dest,
                0,
                [start, 0, 0, start + 4, 1, 1].as_ptr(),
                [0x3f800000].as_ptr(),
                0,
                0,
            );
        }
        viewport(context, 1, [224., 16., 64., 64., 0., 1.].as_ptr());
        draw(context, 3, 1);
        bind(context, 0, 1, &dynamic, &32, &0);
        viewport(context, 1, [320., 16., 64., 64., 0., 1.].as_ptr());
        draw(context, 3, 1);
        drop_buffer(dynamic);
        drop_buffer(dest);
        // fxc /T vs_5_0 /E main /Qstrip_reflect /Qstrip_debug
        // float4 main(float3 pos:POSITION,float4 color:COLOR,out float4 shade:COLOR):SV_Position {shade=color;return float4(pos,1);}
        static SHADER: [u8; 344] = [
            68, 88, 66, 67, 160, 23, 135, 80, 96, 175, 55, 163, 102, 73, 64, 4, 173, 160, 142, 97,
            1, 0, 0, 0, 88, 1, 0, 0, 3, 0, 0, 0, 44, 0, 0, 0, 124, 0, 0, 0, 208, 0, 0, 0, 73, 83,
            71, 78, 72, 0, 0, 0, 2, 0, 0, 0, 8, 0, 0, 0, 56, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0,
            0, 0, 0, 0, 0, 0, 7, 7, 0, 0, 65, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 1, 0, 0,
            0, 15, 15, 0, 0, 80, 79, 83, 73, 84, 73, 79, 78, 0, 67, 79, 76, 79, 82, 0, 171, 79, 83,
            71, 78, 76, 0, 0, 0, 2, 0, 0, 0, 8, 0, 0, 0, 56, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 3, 0,
            0, 0, 0, 0, 0, 0, 15, 0, 0, 0, 68, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 1, 0,
            0, 0, 15, 0, 0, 0, 83, 86, 95, 80, 111, 115, 105, 116, 105, 111, 110, 0, 67, 79, 76,
            79, 82, 0, 171, 171, 83, 72, 69, 88, 128, 0, 0, 0, 80, 0, 1, 0, 32, 0, 0, 0, 106, 8, 0,
            1, 95, 0, 0, 3, 114, 16, 16, 0, 0, 0, 0, 0, 95, 0, 0, 3, 242, 16, 16, 0, 1, 0, 0, 0,
            103, 0, 0, 4, 242, 32, 16, 0, 0, 0, 0, 0, 1, 0, 0, 0, 101, 0, 0, 3, 242, 32, 16, 0, 1,
            0, 0, 0, 54, 0, 0, 5, 114, 32, 16, 0, 0, 0, 0, 0, 70, 18, 16, 0, 0, 0, 0, 0, 54, 0, 0,
            5, 130, 32, 16, 0, 0, 0, 0, 0, 1, 64, 0, 0, 0, 0, 128, 63, 54, 0, 0, 5, 242, 32, 16, 0,
            1, 0, 0, 0, 70, 30, 16, 0, 1, 0, 0, 0, 62, 0, 0, 1,
        ];
        let create_layout: unsafe extern "system" fn(
            Ptr,
            *const usize,
            u32,
            *const u8,
            usize,
            *mut Ptr,
        ) -> i32 = core::mem::transmute(*(*(device as *const *const usize)).add(11));
        let set_layout: unsafe extern "system" fn(Ptr, Ptr) = core::mem::transmute(*cv.add(17));
        let elements = [
            b"POSITION\0".as_ptr() as usize,
            6usize << 32,
            0,
            0,
            b"COLOR\0".as_ptr() as usize,
            28usize << 32,
            0xffffffffusize << 32,
            0,
        ];
        let mut layout: Ptr = core::ptr::null_mut();
        if create_layout(
            device,
            elements.as_ptr(),
            2,
            SHADER.as_ptr(),
            40,
            &mut layout,
        ) >= 0
            || !layout.is_null()
        {
            ExitProcess(59)
        }
        if create_layout(
            device,
            elements.as_ptr(),
            2,
            SHADER.as_ptr(),
            SHADER.len(),
            &mut layout,
        ) < 0
            || layout.is_null()
        {
            ExitProcess(60)
        }
        let compact = [
            0xbf800000u32,
            0x3f800000,
            0,
            0xffff00ff,
            0x3f800000,
            0x3f800000,
            0,
            0xffff00ff,
            0xbf800000,
            0xbf800000,
            0,
            0xffff00ff,
        ];
        let packed_data = [compact.as_ptr() as usize, 0];
        let mut packed: Ptr = core::ptr::null_mut();
        if create_buffer(
            device,
            [48, 1, 1, 0, 0, 0].as_ptr(),
            packed_data.as_ptr(),
            &mut packed,
        ) < 0
            || packed.is_null()
        {
            ExitProcess(61)
        }
        bind(context, 0, 1, &packed, &16, &0);
        set_layout(context, layout);
        viewport(context, 1, [416., 16., 64., 64., 0., 1.].as_ptr());
        draw(context, 3, 0);
        viewport(context, 1, [512., 16., 64., 64., 0., 1.].as_ptr());
        indexed(context, 3, 1, 0);
        type CreateShader = unsafe extern "system" fn(Ptr, *const u8, usize, Ptr, *mut Ptr) -> i32;
        type SetShader = unsafe extern "system" fn(Ptr, Ptr, Ptr, u32);
        let dev_vt = *(device as *const *const usize);
        let make_vs: CreateShader = core::mem::transmute(*dev_vt.add(12));
        let make_ps: CreateShader = core::mem::transmute(*dev_vt.add(15));
        let set_vs: SetShader = core::mem::transmute(*cv.add(11));
        let set_ps: SetShader = core::mem::transmute(*cv.add(9));
        let null = core::ptr::null_mut();
        let mut vs: Ptr = null;
        let mut ps: Ptr = null;
        if make_ps(device, VS.as_ptr(), VS.len(), null, &mut ps) >= 0 || !ps.is_null() {
            ExitProcess(63)
        }
        if make_vs(device, VS.as_ptr(), VS.len(), null, &mut vs) < 0 || vs.is_null() {
            ExitProcess(64)
        }
        if make_ps(device, PS.as_ptr(), PS.len(), null, &mut ps) < 0 || ps.is_null() {
            ExitProcess(65)
        }
        set_vs(context, vs, null, 0);
        set_ps(context, ps, null, 0);
        for shader in [vs, ps] {
            let release_shader: unsafe extern "system" fn(Ptr) -> u32 =
                core::mem::transmute(*(*(shader as *const *const usize)).add(2));
            release_shader(shader);
        }
        viewport(context, 1, [16., 128., 64., 64., 0., 1.].as_ptr());
        draw(context, 3, 0);
        viewport(context, 1, [128., 128., 64., 64., 0., 1.].as_ptr());
        indexed(context, 3, 1, 0);
        set_vs(context, null, null, 0);
        let gray = dx_shader_fixture::GRAY;
        let mut grayscale: Ptr = null;
        if make_ps(device, gray.as_ptr(), gray.len(), null, &mut grayscale) < 0
            || grayscale.is_null()
        {
            ExitProcess(68)
        }
        set_ps(context, grayscale, null, 0);
        viewport(context, 1, [256., 128., 64., 64., 0., 1.].as_ptr());
        draw(context, 3, 0);
        set_ps(context, null, null, 0);
        let release_gray: unsafe extern "system" fn(Ptr) -> u32 =
            core::mem::transmute(*(*(grayscale as *const *const usize)).add(2));
        release_gray(grayscale);
        set_layout(context, core::ptr::null_mut());
        let release_layout: unsafe extern "system" fn(Ptr) -> u32 =
            core::mem::transmute(*(*(layout as *const *const usize)).add(2));
        release_layout(layout);
        drop_buffer(packed);
        flush(context);
        if present(chain, 0, 0) < 0 {
            ExitProcess(45)
        }
        let dc = GetDC(hwnd);
        if GetPixel(dc, 20, 20) != 255 {
            ExitProcess(46)
        }
        if GetPixel(dc, 132, 20) != 255 || GetPixel(dc, 188, 75) != 0xff0000 {
            ExitProcess(50)
        }
        if GetPixel(dc, 228, 20) != 0xffff {
            ExitProcess(57)
        }
        if GetPixel(dc, 324, 20) != 0xff00 {
            ExitProcess(58)
        }
        if GetPixel(dc, 420, 20) != 0xff00ff || GetPixel(dc, 516, 20) != 0xff00ff {
            ExitProcess(62)
        }
        if GetPixel(dc, 36, 148) != 0x404080 || GetPixel(dc, 148, 148) != 0x404080 {
            ExitProcess(66)
        }
        if GetPixel(dc, 20, 132) != 0xff0000 || GetPixel(dc, 132, 132) != 0xff0000 {
            ExitProcess(67)
        }
        if GetPixel(dc, 260, 132) != 0x808080 {
            ExitProcess(69)
        }
        if GetPixel(dc, 75, 75) != 0xff0000 || GetPixel(dc, 15, 20) != 0xff0000 {
            ExitProcess(47)
        }
        ReleaseDC(hwnd, dc);
        let resize: unsafe extern "system" fn(Ptr, u32, u32, u32, u32, u32) -> i32 =
            core::mem::transmute(*vt.add(13));
        let describe: unsafe extern "system" fn(Ptr, *mut u64) -> i32 =
            core::mem::transmute(*vt.add(12));
        let release: unsafe extern "system" fn(Ptr) -> u32 =
            core::mem::transmute(*(*(texture as *const *const usize)).add(2));
        if resize(chain, 0, 320, 240, 0, 0) as u32 != 0x887a0001 {
            ExitProcess(22)
        }
        release(texture);
        if resize(chain, 0, 320, 240, 0, 0) as u32 != 0x887a0001 {
            ExitProcess(23)
        }
        let release_view: unsafe extern "system" fn(Ptr) -> u32 =
            core::mem::transmute(*(*(view as *const *const usize)).add(2));
        release_view(view);
        if resize(chain, 0, 320, 240, 0, 0) as u32 != 0x887a0001 {
            ExitProcess(48)
        }
        reset(context);
        if resize(chain, 0, 320, 240, 87, 0) >= 0
            || describe(chain, desc.as_mut_ptr()) < 0
            || desc[0] != 640 | (480u64 << 32)
        {
            ExitProcess(24)
        }
        if resize(chain, 0, 320, 240, 0, 0) < 0
            || describe(chain, desc.as_mut_ptr()) < 0
            || desc[0] != 320 | (240u64 << 32)
        {
            ExitProcess(25)
        }
        texture = core::ptr::null_mut();
        if buffer(chain, 0, iid.as_ptr(), &mut texture) < 0 || texture.is_null() {
            ExitProcess(26)
        }
        let tex_desc: unsafe extern "system" fn(Ptr, *mut u32) =
            core::mem::transmute(*(*(texture as *const *const usize)).add(10));
        let mut td = [0u32; 11];
        tex_desc(texture, td.as_mut_ptr());
        if td[0] != 320 || td[1] != 240 || td[4] != 28 {
            ExitProcess(27)
        }
        if rtv(device, texture, core::ptr::null_mut(), &mut view) < 0 {
            ExitProcess(28)
        }
        clear(context, view, [0., 1., 0., 1.].as_ptr());
        upload(
            context,
            texture,
            0,
            [319, 239, 0, 320, 240, 1].as_ptr(),
            [0xff0000ff].as_ptr(),
            4,
            0,
        );
        if present(chain, 0, 0) < 0 {
            ExitProcess(29)
        }
        let dc = GetDC(hwnd);
        if GetPixel(dc, 637, 479) != 0xff00
            || GetPixel(dc, 638, 478) != 255
            || GetPixel(dc, 639, 479) != 255
        {
            ExitProcess(30)
        }
        ReleaseDC(hwnd, dc);
        release_view(view);
        release(texture);
        if resize(chain, 2, 0, 0, 28, 0) < 0
            || describe(chain, desc.as_mut_ptr()) < 0
            || desc[0] != 640 | (480u64 << 32)
        {
            ExitProcess(31)
        }
        let mut frames = 0;
        if count(chain, &mut frames) < 0 || frames != 5 {
            ExitProcess(16)
        }
        let containing: unsafe extern "system" fn(Ptr, *mut Ptr) -> i32 =
            core::mem::transmute(*vt.add(15));
        let set_full: unsafe extern "system" fn(Ptr, i32, Ptr) -> i32 =
            core::mem::transmute(*vt.add(10));
        let get_full: unsafe extern "system" fn(Ptr, *mut i32, *mut Ptr) -> i32 =
            core::mem::transmute(*vt.add(11));
        let mut output: Ptr = core::ptr::null_mut();
        if containing(chain, &mut output) < 0 || output.is_null() {
            ExitProcess(32)
        }
        let ov = *(output as *const *const usize);
        let release_output: unsafe extern "system" fn(Ptr) -> u32 =
            core::mem::transmute(*ov.add(2));
        let info: unsafe extern "system" fn(Ptr, *mut u32) -> i32 =
            core::mem::transmute(*ov.add(7));
        let modes: unsafe extern "system" fn(Ptr, u32, u32, *mut u32, *mut u32) -> i32 =
            core::mem::transmute(*ov.add(8));
        let closest: unsafe extern "system" fn(Ptr, *const u32, *mut u32, Ptr) -> i32 =
            core::mem::transmute(*ov.add(9));
        let mut display = [0u32; 24];
        if info(output, display.as_mut_ptr()) < 0
            || display[18] == 0
            || display[19] == 0
            || display[20] != 1
        {
            ExitProcess(33)
        }
        let mut num = 0;
        if modes(output, 28, 0, &mut num, core::ptr::null_mut()) < 0 || num != 1 {
            ExitProcess(34)
        }
        let mut mode = [0u32; 7];
        num = 0;
        if modes(output, 28, 0, &mut num, mode.as_mut_ptr()) as u32 != 0x887a0003 || num != 1 {
            ExitProcess(35)
        }
        if modes(output, 28, 0, &mut num, mode.as_mut_ptr()) < 0
            || mode[0] != display[18]
            || mode[1] != display[19]
            || mode[4] != 28
        {
            ExitProcess(36)
        }
        let mut matched = [0u32; 7];
        if closest(output, mode.as_ptr(), matched.as_mut_ptr(), device) < 0
            || matched[0] != mode[0]
            || matched[1] != mode[1]
        {
            ExitProcess(37)
        }
        let mut state = -1;
        let mut target = output;
        if get_full(chain, &mut state, &mut target) < 0 || state != 0 || !target.is_null() {
            ExitProcess(38)
        }
        if set_full(chain, 1, output) < 0
            || get_full(chain, &mut state, &mut target) < 0
            || state != 1
            || target.is_null()
        {
            ExitProcess(39)
        }
        if describe(chain, desc.as_mut_ptr()) < 0 || desc[7] as u32 != 0 {
            ExitProcess(40)
        }
        release_output(target);
        if set_full(chain, 0, output) >= 0 || set_full(chain, 0, core::ptr::null_mut()) < 0 {
            ExitProcess(41)
        }
        if get_full(chain, &mut state, &mut target) < 0
            || state != 0
            || !target.is_null()
            || describe(chain, desc.as_mut_ptr()) < 0
            || desc[7] as u32 != 1
        {
            ExitProcess(42)
        }
        release_output(output);
        let msg = b"HKOS_DX11_GRAY_OK\n";
        let stdout = GetStdHandle((-11i32) as u32);
        let mut written: u32 = 0;
        WriteFile(
            stdout,
            msg.as_ptr(),
            msg.len() as u32,
            &mut written,
            core::ptr::null_mut(),
        );
        ExitProcess(0);
    }
}
