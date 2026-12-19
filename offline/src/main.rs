// SPDX-License-Identifier: Apache-2.0
//! Static x86-64 Linux ELF. Uses the kernel syscall ABI directly, without libc.
#![no_std]
#![no_main]
use base64::{engine::general_purpose::STANDARD, Engine};
use core::{
    arch::{asm, global_asm},
    ffi::CStr,
    fmt::{self, Write},
};
global_asm!(
    ".global _start",
    "_start:",
    "mov rdi,rsp",
    "and rsp,-16",
    "call run",
    "ud2"
);

fn syscall(n: usize, a: usize, b: usize, c: usize) -> isize {
    let ret: isize;
    unsafe {
        asm!("syscall",inlateout("rax") n=>ret,in("rdi") a,in("rsi") b,in("rdx") c,lateout("rcx") _,lateout("r11") _,options(nostack))
    }
    ret
}
fn exit(n: usize) -> ! {
    syscall(60, n, 0, 0);
    loop {
        core::hint::spin_loop()
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    exit(2)
}
struct Output;
impl Write for Output {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        emit(s.as_bytes()).ok_or(fmt::Error)
    }
}
fn emit(mut bytes: &[u8]) -> Option<()> {
    while !bytes.is_empty() {
        let n = syscall(1, 1, bytes.as_ptr() as usize, bytes.len());
        if n <= 0 {
            return None;
        }
        bytes = &bytes[n as usize..];
    }
    Some(())
}
fn execute(args: &[*const i8]) -> Option<()> {
    let raw = |i: usize| Some(unsafe { CStr::from_ptr(*args.get(i)?) });
    let arg = |i| raw(i)?.to_str().ok();
    match arg(1).unwrap_or("help") {
        "help" => emit(include_bytes!("../HELP.txt"))?,
        "cal" => {
            let year = arg(2)?.parse::<i32>().ok()?;
            let month = time::Month::try_from(arg(3)?.parse::<u8>().ok()?).ok()?;
            let first = time::Date::from_calendar_date(year, month, 1).ok()?;
            let mut col = first.weekday().number_days_from_monday();
            writeln!(Output, "{month} {year}\nMo Tu We Th Fr Sa Su").ok()?;
            for _ in 0..col {
                emit(b"   ")?
            }
            for d in 1..=31 {
                if time::Date::from_calendar_date(year, month, d).is_err() {
                    break;
                }
                write!(Output, "{d:2} ").ok()?;
                col += 1;
                if col == 7 {
                    emit(b"\n")?;
                    col = 0
                }
            }
            if col != 0 {
                emit(b"\n")?
            }
        }
        "calc" => {
            let a = arg(2)?.parse::<i64>().ok()?;
            let b = arg(4)?.parse::<i64>().ok()?;
            let answer = match arg(3)? {
                "+" => a.checked_add(b),
                "-" => a.checked_sub(b),
                "x" | "*" => a.checked_mul(b),
                "/" => a.checked_div(b),
                "%" => a.checked_rem(b),
                _ => None,
            }?;
            writeln!(Output, "= {answer}").ok()?;
        }
        "encode" | "decode" => {
            let mut buf = [0u8; 4096];
            let text = arg(2)?;
            let n = if arg(1)? == "encode" {
                STANDARD.encode_slice(text, &mut buf).ok()?
            } else {
                STANDARD.decode_slice(text, &mut buf).ok()?
            };
            emit(&buf[..n])?;
            emit(b"\n")?;
        }
        "read" | "count" => {
            let display = arg(1)? == "read";
            let fd = syscall(2, raw(2)?.as_ptr() as usize, 0, 0);
            if fd < 0 {
                return None;
            }
            let mut buf = [0u8; 4096];
            let (mut lines, mut words, mut bytes, mut inside) = (0u64, 0u64, 0u64, false);
            loop {
                let n = syscall(0, fd as usize, buf.as_mut_ptr() as usize, buf.len());
                if n < 0 {
                    return None;
                }
                if n == 0 {
                    break;
                }
                let data = &buf[..n as usize];
                if display {
                    emit(data)?
                } else {
                    bytes += n as u64;
                    for &b in data {
                        lines += (b == 10) as u64;
                        let word = !b.is_ascii_whitespace();
                        words += (word && !inside) as u64;
                        inside = word
                    }
                }
            }
            syscall(3, fd as usize, 0, 0);
            if !display {
                writeln!(Output, "{lines} lines, {words} words, {bytes} bytes").ok()?
            }
        }
        _ => return None,
    }
    Some(())
}
#[no_mangle]
unsafe extern "C" fn run(stack: *const usize) -> ! {
    let args = core::slice::from_raw_parts(stack.add(1) as *const *const i8, *stack);
    if execute(args).is_none() {
        let _ = emit(b"Check the arguments or file. Run /bin/offline help\n");
        exit(1)
    }
    exit(0)
}
