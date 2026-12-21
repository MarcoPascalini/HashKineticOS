#![no_std]
#![no_main]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo)->!{unsafe{ExitProcess(90)}}
#[link(name="kernel32")]
extern "system"{
 fn VerSetConditionMask(mask:u64,field:u32,op:u8)->u64;
 fn VerifyVersionInfoW(info:*const u32,fields:u32,conditions:u64)->i32;
 fn CreateSemaphoreExW(sa:usize,initial:i32,max:i32,name:usize,flags:u32,rights:u32)->u64;
 fn ReleaseSemaphore(h:u64,count:i32,previous:*mut i32)->i32;
 fn GetStartupInfoW(info:*mut u64);
 fn GetCommandLineW()->*const u16;
 fn CreateProcessW(path:*const u16,cmd:*mut u16,pa:usize,ta:usize,inherit:u32,flags:u32,env:usize,dir:usize,start:*const u64,pi:*mut u64)->i32;
 fn WaitForSingleObject(h:u64,ms:u32)->u32;
 fn GetExitCodeProcess(h:u64,c:*mut u32)->i32;
 fn GetExitCodeThread(h:u64,c:*mut u32)->i32;
 fn CloseHandle(h:u64)->i32;
 fn GetLastError()->u32;
 fn ExitProcess(c:u32)->!;
}
#[no_mangle]
pub unsafe extern "system" fn mainCRTStartup()->!{
 let mut line=GetCommandLineW();
 while *line!=0 {if *line==b'!' as u16 {ExitProcess(42)}line=line.add(1);}
 let mask=VerSetConditionMask(VerSetConditionMask(0,2,3),1,3);
 static mut VERSION: [u32;71]=[0;71];
 let version = &mut *core::ptr::addr_of_mut!(VERSION);
 version[0]=284;
 version[1]=9;
 version[2]=99;
 if mask!=27 || VerifyVersionInfoW(version.as_ptr(),3,mask)==0 {ExitProcess(12)}
 version[1]=10;
 if VerifyVersionInfoW(version.as_ptr(),3,mask)!=0 || GetLastError()!=1150 {ExitProcess(13)}
 let sem=CreateSemaphoreExW(0,0,1,0,0,0x1f0003);
 if sem==0 || WaitForSingleObject(sem,0)!=258 {ExitProcess(7)}
 let mut previous=-1;
 if ReleaseSemaphore(sem,1,&mut previous)==0 || previous!=0 {ExitProcess(8)}
 if ReleaseSemaphore(sem,1,core::ptr::null_mut())!=0 || GetLastError()!=298 {ExitProcess(9)}
 if WaitForSingleObject(sem,0)!=0 || WaitForSingleObject(sem,0)!=258 || CloseHandle(sem)==0 {ExitProcess(10)}
 if CreateSemaphoreExW(0,0,1,0,1,0x1f0003)!=0 || GetLastError()!=87 {ExitProcess(11)}
 let mut cmd=[0u16;64];
 for (i,u) in "C:\\tmp\\child.exe !".encode_utf16().enumerate(){cmd[i]=u;}
 let mut start=[0u64;13];GetStartupInfoW(start.as_mut_ptr());
 let mut pi=[0u64;3];
 if CreateProcessW(0 as _,cmd.as_mut_ptr(),0,0,1,0,0,0,start.as_ptr(),pi.as_mut_ptr())==0{ExitProcess(1000+GetLastError())}
 if pi[2] as u32==0 || pi[2]>>32==0 {ExitProcess(2)}
 if WaitForSingleObject(pi[0],5000)!=0 || WaitForSingleObject(pi[1],5000)!=0 {ExitProcess(3)}
 let mut c=0;
 if GetExitCodeProcess(pi[0],&mut c)==0 || c!=42{ExitProcess(4)}
 if GetExitCodeThread(pi[1],&mut c)==0 || c!=42{ExitProcess(5)}
 if CloseHandle(pi[0])==0 || CloseHandle(pi[1])==0{ExitProcess(6)}
 ExitProcess(0)
}
