# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# HashKineticOS legacy BIOS loader (AT&T syntax).
# Memory: 0x500 boot drive, 0x5000 E820 table, 0x6000 VBE info, 0x6200 VBE mode info,
# 0x7C00 stage 1, 0x7E00 stage 2 + bss (< 0x20000), 0x20000 disk bounce buffer (32 KiB),
# 0x30000 boot page tables, 0x40000 extra page-table pool, 0x60000-0x70000 stack.
# Kernel ELF staging starts at 128 MiB; kernel destination starts at 32 MiB.
.set KERNEL_STAGE, 0x08000000

.section .stage1, "ax"
.code16
.global stage1_start
stage1_start:
    ljmp $0, $s1_go
s1_go:
    cli
    xorw %ax, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss
    movw $0x7c00, %sp
    sti
    movb %dl, 0x500
    # El Torito loads the complete 65-sector loader (rounded to 17 CD blocks).
    cmpl $0, optical_lba
    jne stage2_entry
    movb $0x41, %ah
    movw $0x55aa, %bx
    int $0x13
    jc s1_fail
    cmpw $0xaa55, %bx
    jne s1_fail
    movw $s1_dap, %si
    movb $0x42, %ah
    movb 0x500, %dl
    int $0x13
    jc s1_fail
    jmp stage2_entry
s1_fail:
    movw $s1_msg, %si
s1_print:
    lodsb
    testb %al, %al
    jz s1_halt
    movb $0x0e, %ah
    xorw %bx, %bx
    int $0x10
    jmp s1_print
s1_halt:
    hlt
    jmp s1_halt
s1_msg: .asciz "HKOS: cannot read loader (needs LBA disk BIOS)"
.balign 4
s1_dap:
    .byte 16, 0
    .word 64
    .word 0x7e00, 0
    .quad 1
    .ascii "HKCDLBA!"
optical_lba:
    .long 0

.section .hkheader, "aw"
.global hk_header
hk_header:
    .ascii "HKBIOS01"
    .long 0, 0, 0, 0, 0, 0

.section .stage2data, "aw"
.balign 8
gdt:
    .quad 0
    .quad 0x00af9a000000ffff
    .quad 0x00cf92000000ffff
gdtr:
    .word 23
    .long gdt
.balign 4
dap:
    .byte 16, 0
dap_count:
    .word 0
    .word 0x0000, 0x2000
dap_lba:
    .quad 0
.global hk_initrd_addr
hk_initrd_addr: .long 0
.global hk_vbe_ok
hk_vbe_ok: .byte 0
best_score: .byte 0
best_mode: .word 0
vbe_seg: .word 0
msg_e820: .asciz "HKOS_BIOS_E820_ERROR\r\n"
msg_stage: .asciz "HKOS_BIOS_STAGING_RANGE_ERROR\r\n"
msg_disk: .asciz "HKOS_BIOS_DISK_ERROR\r\n"
msg_hello: .asciz "HKOS_BIOS_STAGE2\r\n"

.section .stage2, "ax"
.code16
.global stage2_entry
stage2_entry:
    movw $msg_hello, %si
    call puts
    call e820
    call a20
    call load_all
    call vbe
    jmp enter_long

# si = NUL-terminated string -> COM1 and BIOS teletype.
puts:
    lodsb
    testb %al, %al
    jz puts_done
    movb %al, %bl
    movw $0x3fd, %dx
puts_wait:
    inb %dx, %al
    testb $0x20, %al
    jz puts_wait
    movw $0x3f8, %dx
    movb %bl, %al
    outb %al, %dx
    movb $0x0e, %ah
    movb %bl, %al
    pushw %si
    xorw %bx, %bx
    int $0x10
    popw %si
    jmp puts
puts_done:
    ret

fail_e820:
    movw $msg_e820, %si
    jmp fail
fail_disk:
    movw $msg_disk, %si
fail:
    call puts
fail_halt:
    cli
    hlt
    jmp fail_halt

e820:
    movw $0x5008, %di
    xorl %ebx, %ebx
    movw $0, 0x5000
e820_loop:
    movl $0xe820, %eax
    movl $0x534d4150, %edx
    movl $24, %ecx
    movl $1, 20(%di)
    int $0x15
    jc e820_done
    cmpl $0x534d4150, %eax
    jne e820_done
    movl 8(%di), %eax
    orl 12(%di), %eax
    jz e820_skip
    incw 0x5000
    addw $24, %di
    cmpw $128, 0x5000
    jae e820_done
e820_skip:
    testl %ebx, %ebx
    jnz e820_loop
e820_done:
    cmpw $0, 0x5000
    je fail_e820
    ret

a20:
    movw $0x2401, %ax
    int $0x15
    inb $0x92, %al
    orb $2, %al
    andb $0xfe, %al
    outb %al, $0x92
    ret

# Enter "unreal" mode: FS gets a flat 4 GiB limit while staying in real mode.
unreal:
    cli
    lgdtl gdtr
    movl %cr0, %eax
    orb $1, %al
    movl %eax, %cr0
    jmp unreal_pm
unreal_pm:
    movw $0x10, %bx
    movw %bx, %fs
    andb $0xfe, %al
    movl %eax, %cr0
    jmp unreal_rm
unreal_rm:
    xorw %bx, %bx
    movw %bx, %ds
    sti
    ret

# Validate sector-rounded staging extent before any high-memory writes.
# Require one usable E820 record covering it and no overlapping reserved record.
load_all:
    cmpl $0x49424b48, hk_header
    jne stage_fail
    cmpl $0x3130534f, hk_header+4
    jne stage_fail
    movl hk_header+24, %eax
    testl %eax, %eax
    jz stage_fail
    addl $511, %eax
    jc stage_fail
    shrl $9, %eax
    cmpl hk_header+12, %eax
    jne stage_fail
    movl hk_header+28, %eax
    addl $511, %eax
    jc stage_fail
    shrl $9, %eax
    cmpl hk_header+20, %eax
    jne stage_fail
    movl hk_header+24, %edi
    addl $(KERNEL_STAGE+4095), %edi
    jc stage_fail
    andl $0xfffff000, %edi
    movl %edi, hk_initrd_addr
    movl hk_header+20, %eax
    cmpl $0x7fffff, %eax
    ja stage_fail
    shll $9, %eax
    addl %eax, %edi
    jc stage_fail
    # EDI = exclusive staging end. EBP records usable coverage.
    xorl %ebp, %ebp
    movw $0x5008, %si
    movw 0x5000, %cx
stage_scan:
    cmpl $0, 4(%si)
    jne stage_next
    movl (%si), %eax
    cmpl %edi, %eax
    jae stage_next
    movl %eax, %edx
    addl 8(%si), %edx
    jc stage_saturate
    cmpl $0, 12(%si)
    je stage_end
stage_saturate:
    movl $0xffffffff, %edx
stage_end:
    cmpl $KERNEL_STAGE, %edx
    jbe stage_next
    cmpl $1, 16(%si)
    jne stage_fail
    cmpl $KERNEL_STAGE, %eax
    ja stage_next
    cmpl %edi, %edx
    jb stage_next
    movl $1, %ebp
stage_next:
    addw $24, %si
    loop stage_scan
    testl %ebp, %ebp
    jz stage_fail
    movl $KERNEL_STAGE, %edi
    movl hk_header+8, %eax
    movl hk_header+12, %ecx
    call load_blob
    movl hk_initrd_addr, %edi
    movl hk_header+16, %eax
    movl hk_header+20, %ecx
    call load_blob
    ret

stage_fail:
    movw $msg_stage, %si
    jmp fail

# eax = first LBA, ecx = sector count, edi = destination (physical, may be > 1 MiB).
load_blob:
    testl %ecx, %ecx
    jz load_done
    movl %ecx, %edx
    cmpl $64, %edx
    jbe load_n
    movl $64, %edx
load_n:
    movw %dx, dap_count
    movl %eax, dap_lba
    movl $0, dap_lba+4
    pushal
    cmpl $0, optical_lba
    je 1f
    # Payload offsets are 4 KiB aligned. Round the last transfer up to a
    # CD block while copying only the requested bytes from the bounce buffer.
    shrl $2, %eax
    addl optical_lba, %eax
    movl %eax, dap_lba
    addw $3, %dx
    shrw $2, %dx
    movw %dx, dap_count
1:
    movw $dap, %si
    movb $0x42, %ah
    movb 0x500, %dl
    int $0x13
    jc fail_disk
    call unreal
    popal
    pushl %ecx
    movl %edx, %ecx
    shll $7, %ecx
    movl $0x20000, %esi
load_copy:
    movl %fs:(%esi), %ebx
    movl %ebx, %fs:(%edi)
    addl $4, %esi
    addl $4, %edi
    decl %ecx
    jnz load_copy
    popl %ecx
    addl %edx, %eax
    subl %edx, %ecx
    jmp load_blob
load_done:
    ret

# Pick a 32-bpp linear-framebuffer VBE mode: 1280x800, else 1024x768, else any 800..1920 wide.
vbe:
    xorw %ax, %ax
    movw %ax, %es
    movw $0x6000, %di
    movl $0x32454256, (%di)
    movw $0x4f00, %ax
    int $0x10
    cmpw $0x004f, %ax
    jne vbe_none
    movw 0x600e, %si
    movw 0x6010, %ax
    movw %ax, vbe_seg
vbe_loop:
    movw vbe_seg, %ax
    movw %ax, %gs
    movw %gs:(%si), %cx
    cmpw $0xffff, %cx
    je vbe_set
    addw $2, %si
    pushw %si
    pushw %cx
    xorw %ax, %ax
    movw %ax, %es
    movw $0x4f01, %ax
    movw $0x6200, %di
    int $0x10
    popw %cx
    popw %si
    cmpw $0x004f, %ax
    jne vbe_loop
    movw 0x6200, %ax
    andw $0x91, %ax
    cmpw $0x91, %ax
    jne vbe_loop
    cmpb $32, 0x6219
    jne vbe_loop
    cmpb $6, 0x621b
    jne vbe_loop
    movw 0x6212, %ax
    movw 0x6214, %dx
    cmpw $800, %ax
    jb vbe_loop
    cmpw $1920, %ax
    ja vbe_loop
    cmpw $1200, %dx
    ja vbe_loop
    movb $1, %bl
    cmpw $1024, %ax
    jne vbe_s2
    cmpw $768, %dx
    jne vbe_s2
    movb $2, %bl
vbe_s2:
    cmpw $1280, %ax
    jne vbe_s3
    cmpw $800, %dx
    jne vbe_s3
    movb $3, %bl
vbe_s3:
    cmpb best_score, %bl
    jbe vbe_loop
    movb %bl, best_score
    movw %cx, best_mode
    jmp vbe_loop
vbe_set:
    cmpb $0, best_score
    je vbe_none
    xorw %ax, %ax
    movw %ax, %es
    movw best_mode, %cx
    movw $0x4f01, %ax
    movw $0x6200, %di
    int $0x10
    movw $0x4f02, %ax
    movw best_mode, %bx
    orw $0x4000, %bx
    int $0x10
    cmpw $0x004f, %ax
    jne vbe_none
    movb $1, hk_vbe_ok
vbe_none:
    xorw %ax, %ax
    movw %ax, %es
    ret

enter_long:
    cli
    movb $0xff, %al
    outb %al, $0x21
    outb %al, $0xa1
    movw $0x3000, %ax
    movw %ax, %es
    xorw %di, %di
    xorl %eax, %eax
    movw $0x1800, %cx
    rep stosl
    movl $0x31003, %es:0
    movl $0x32003, %es:0x1000
    movl $0x33003, %es:0x1008
    movl $0x34003, %es:0x1010
    movl $0x35003, %es:0x1018
    movw $0x2000, %di
    movl $0x83, %eax
    movw $2048, %cx
pd_fill:
    movl %eax, %es:(%di)
    addl $0x200000, %eax
    addw $8, %di
    loop pd_fill
    xorw %ax, %ax
    movw %ax, %es
    lgdtl gdtr
    movl %cr4, %eax
    orl $0x20, %eax
    movl %eax, %cr4
    movl $0x30000, %eax
    movl %eax, %cr3
    movl $0x80000001, %eax
    cpuid
    movl %edx, %esi
    movl $0xc0000080, %ecx
    rdmsr
    orl $0x100, %eax
    testl $0x100000, %esi
    jz no_nx
    orl $0x800, %eax
no_nx:
    wrmsr
    movl %cr0, %eax
    orl $0x80000001, %eax
    movl %eax, %cr0
    ljmp $0x08, $long_entry

.code64
long_entry:
    movw $0x10, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss
    movw %ax, %fs
    movw %ax, %gs
    movq $0x70000, %rsp
    movq $__bss_start, %rdi
    movq $__bss_end, %rcx
    subq %rdi, %rcx
    xorl %eax, %eax
    rep stosb
    call stage3_main
long_halt:
    hlt
    jmp long_halt
