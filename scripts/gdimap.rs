#![no_std]
#![no_main]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo)->! {unsafe{ExitProcess(99)}}
#[link(name="kernel32",kind="raw-dylib")]
extern "system" {fn ExitProcess(c:u32)->!;}
#[link(name="gdi32",kind="raw-dylib")]
extern "system" {
 fn CreateCompatibleDC(d:usize)->usize;
 fn CreateCompatibleBitmap(d:usize,w:i32,h:i32)->usize;
 fn SelectObject(d:usize,b:usize)->usize;
 fn SetMapMode(d:usize,m:i32)->i32;
 fn SetViewportOrgEx(d:usize,x:i32,y:i32,p:usize)->i32;
 fn SetWindowExtEx(d:usize,x:i32,y:i32,p:usize)->i32;
 fn SetViewportExtEx(d:usize,x:i32,y:i32,p:usize)->i32;
 fn LPtoDP(d:usize,p:*mut i32,n:i32)->i32;
 fn DPtoLP(d:usize,p:*mut i32,n:i32)->i32;
 fn SetPixel(d:usize,x:i32,y:i32,c:u32)->u32;
 fn GetPixel(d:usize,x:i32,y:i32)->u32;
}
#[no_mangle]
pub unsafe extern "system" fn start()->! {
 let d=CreateCompatibleDC(0);
 if d==0 || SelectObject(d,CreateCompatibleBitmap(d,32,32))==0 {ExitProcess(1)}
 let mut p=[254,254];
 if SetMapMode(d,2)!=1 || LPtoDP(d,p.as_mut_ptr(),1)==0 || p!=[96,-96] {ExitProcess(2)}
 if SetMapMode(d,8)!=2 || SetWindowExtEx(d,2,2,0)==0 || SetViewportExtEx(d,4,-6,0)==0 || SetViewportOrgEx(d,1,25,0)==0 {ExitProcess(3)}
 p=[3,4];
 if LPtoDP(d,p.as_mut_ptr(),1)==0 || p!=[7,13] {ExitProcess(4)}
 if DPtoLP(d,p.as_mut_ptr(),1)==0 || p!=[3,4] {ExitProcess(5)}
 if SetPixel(d,3,4,0x123456)!=0x123456 {ExitProcess(6)}
 if SetMapMode(d,1)!=8 || SetViewportOrgEx(d,0,0,0)==0 || GetPixel(d,7,13)!=0x123456 {ExitProcess(7)}
 ExitProcess(0)
}
