#![no_std]
#![no_main]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }

// Query the real guest thread and check both Linux ABI revisions and
// rejection paths. Bytes beyond the requested structure must not change.
core::arch::global_asm!(r#"
.global _start
_start:
    sub rsp, 80
    mov rsi, rsp
    xor edi, edi
    xor r10d, r10d
    mov edx, 47
    mov eax, 315
    syscall
    cmp rax, -22
    jne fail
    mov edx, 48
    mov qword ptr [rsp + 48], -1
    mov eax, 315
    syscall
    test rax, rax
    jne fail
    cmp dword ptr [rsp], 48
    jne fail
    cmp qword ptr [rsp + 48], -1
    jne fail
    mov eax, 145
    syscall
    cmp eax, dword ptr [rsp + 4]
    jne fail
    mov edx, 80
    mov qword ptr [rsp + 56], -1
    mov eax, 315
    syscall
    test rax, rax
    jne fail
    cmp dword ptr [rsp], 56
    jne fail
    cmp dword ptr [rsp + 52], 1024
    jne fail
    cmp qword ptr [rsp + 56], -1
    jne fail
    mov r10d, 1
    mov eax, 315
    syscall
    cmp rax, -22
    jne fail
    # Private FUTEX_WAKE_OP, add -1 to the second word and compare old == 7.
    mov dword ptr [rsp + 4], 7
    mov rdi, rsp
    mov esi, 133
    mov edx, 1
    mov r10d, 1
    lea r8, [rsp + 4]
    mov r9d, 0x10fff007
    mov eax, 202
    syscall
    test rax, rax
    jne fail
    cmp dword ptr [rsp + 4], 6
    jne fail
    inc r8
    mov eax, 202
    syscall
    cmp rax, -22
    jne fail
    mov eax, 1
    mov edi, 1
    lea rsi, [rip + message]
    mov edx, 13
    syscall
    xor edi, edi
    jmp done
fail:
    mov edi, 1
done:
    mov eax, 60
    syscall
    ud2
message:
    .ascii "SCHEDATTR_OK\n"
"#);
