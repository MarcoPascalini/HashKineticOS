#![no_std]
#![no_main]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }

core::arch::global_asm!(r#"
.global _start
_start:
    mov eax,9
    xor edi,edi
    mov esi,274432
    mov edx,3
    mov r10d,34
    mov r8,-1
    xor r9d,r9d
    syscall
    test rax,rax
    js fail
    mov r12,rax
    mov ecx,67
fill:
    mov byte ptr [rax],77
    add rax,4096
    loop fill
    mov eax,28
    lea rdi,[r12+1]
    mov esi,1
    mov edx,4
    syscall
    cmp rax,-22
    jne fail
    lea rdi,[r12+4096]
    mov esi,262145
    mov eax,28
    syscall
    test rax,rax
    jne fail
    cmp byte ptr [r12],77
    jne fail
    cmp byte ptr [r12+270336],77
    jne fail
    mov ecx,65
verify:
    cmp byte ptr [rdi],0
    jne fail
    mov byte ptr [rdi],33
    cmp byte ptr [rdi],33
    jne fail
    add rdi,4096
    loop verify
    mov eax,1
    mov edi,1
    lea rsi,[rip+msg]
    mov edx,12
    syscall
    xor edi,edi
    jmp done
fail:
    mov edi,1
done:
    mov eax,60
    syscall
msg: .ascii "DISCARD_OK!\n"
"#);
