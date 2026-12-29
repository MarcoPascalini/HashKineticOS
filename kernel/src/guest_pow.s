# Position-independent Win64 pow(double x, double y). Only executes in ring 3.
# Use the caller's shadow space and leave the x87 stack balanced.
.text
.globl hkos_guest_pow
hkos_guest_pow:
    movq rax, xmm0
    movq rdx, xmm1
    mov rcx, 0x3ff0000000000000
    cmp rax, rcx
    je .Lpow_one
    mov r8, rdx
    btr r8, 63
    test r8, r8
    jz .Lpow_one
    mov r9, 0x7ff0000000000000
    mov r10, rax
    btr r10, 63
    cmp r10, r9
    ja .Lpow_nan
    cmp r8, r9
    ja .Lpow_nan
    je .Lpow_infinite_y
    xor r11d, r11d
    test rax, rax
    jns .Lpow_magnitude
    mov rax, 0x4340000000000000
    cmp r8, rax
    jae .Lpow_magnitude
    cvttsd2si rax, xmm1
    cvtsi2sd xmm2, rax
    ucomisd xmm2, xmm1
    jne .Lpow_fraction
    shl rax, 63
    mov r11, rax
    jmp .Lpow_magnitude
.Lpow_fraction:
    test r10, r10
    jz .Lpow_magnitude
    cmp r10, r9
    jne .Lpow_nan
.Lpow_magnitude:
    test r10, r10
    jz .Lpow_limit
    cmp r10, r9
    je .Lpow_limit
    mov [rsp+8], r10
    mov [rsp+16], rdx
    fld qword ptr [rsp+16]
    fld qword ptr [rsp+8]
    fyl2x
    fld st(0)
    frndint
    fxch st(1)
    fsub st(0), st(1)
    f2xm1
    fld1
    faddp
    fscale
    fstp st(1)
    fstp qword ptr [rsp+8]
    mov r10, [rsp+8]
    jmp .Lpow_sign
.Lpow_infinite_y:
    xor r11d, r11d
    cmp r10, rcx
    je .Lpow_one
    mov r10d, 0
    cmova r10, r9
.Lpow_limit:
    test rdx, rdx
    jns .Lpow_sign
    xor r10, r9
.Lpow_sign:
    or r10, r11
    movq xmm0, r10
    ret
.Lpow_nan:
    mov rcx, 0x7ff8000000000000
.Lpow_one:
    movq xmm0, rcx
    ret
    .fill 320 - (. - hkos_guest_pow), 1, 0xcc
