option casemap:none
EXTERN __imp_RtlUnwind:QWORD
EXTERN __imp_RtlUnwindEx:QWORD
EXTERN scope_handler:QWORD
PUBLIC __C_specific_handler
PUBLIC unwind_transfer
.code
__C_specific_handler PROC
    jmp QWORD PTR [scope_handler]
__C_specific_handler ENDP
; RCX is either NULL for RtlUnwind or the context buffer for RtlUnwindEx.
unwind_transfer PROC FRAME
    push rbx
    .pushreg rbx
    sub rsp, 48
    .allocstack 48
    .endprolog
    mov [rsp+32], rsp
    mov ebx, 1234h
    mov r8, rcx
    mov rcx, rsp
    lea rdx, resumed
    call nested_frame
    mov eax, 151
    jmp finished
resumed:
    cmp rax, 5678h
    jne bad
    cmp rbx, 1234h
    jne bad
    cmp rsp, [rsp+32]
    jne bad
    xor eax, eax
    jmp finished
bad:
    mov eax, 152
finished:
    add rsp, 48
    pop rbx
    ret
unwind_transfer ENDP

nested_frame PROC FRAME
    push rbx
    .pushreg rbx
    sub rsp, 48
    .allocstack 48
    .endprolog
    mov ebx, 9876h
    mov r9d, 5678h
    test r8, r8
    jz basic
    mov [rsp+32], r8
    mov qword ptr [rsp+40], 0
    xor r8d, r8d
    call qword ptr [__imp_RtlUnwindEx]
    nop
    jmp unexpected
basic:
    call qword ptr [__imp_RtlUnwind]
    nop
unexpected:
    add rsp, 48
    pop rbx
    ret
nested_frame ENDP
EXTERN __imp_RaiseException:QWORD
PUBLIC frame_search
.data
seen DWORD 0
.code
pass_handler PROC
    cmp DWORD PTR [rcx], 12345h
    jne skip_pass
    cmp [r9+24], rdx
    jne skip_pass
    mov seen, 1
skip_pass:
    mov eax, 1
    ret
pass_handler ENDP
resume_handler PROC
    cmp seen, 1
    jne skip_resume
    cmp [r9+24], rdx
    jne skip_resume
    mov seen, 2
skip_resume:
    xor eax, eax
    ret
resume_handler ENDP
raise_inner PROC FRAME:pass_handler
    sub rsp, 40
    .allocstack 40
    .endprolog
    mov ecx, 12345h
    xor edx, edx
    xor r8d, r8d
    xor r9d, r9d
    call [__imp_RaiseException]
    nop
    add rsp, 40
    ret
raise_inner ENDP
frame_search PROC FRAME:resume_handler
    sub rsp, 40
    .allocstack 40
    .endprolog
    mov seen, 0
    call raise_inner
    mov eax, seen
    add rsp, 40
    ret
frame_search ENDP
END
