.global _start
.section .text
_start:
    cmpl $1,(%esp)
    jb fail
    mov $20,%eax
    int $0x80
    test %eax,%eax
    jle fail
    mov $4,%eax
    mov $1,%ebx
    mov $message,%ecx
    mov $length,%edx
    int $0x80
    cmp $length,%eax
    jne fail
    mov $1,%eax
    xor %ebx,%ebx
    int $0x80
fail:
    mov $1,%eax
    mov $1,%ebx
    int $0x80
.section .rodata
message: .ascii "LINUX32 PASS\n"
.set length, .-message
.section .note.GNU-stack,"",@progbits
