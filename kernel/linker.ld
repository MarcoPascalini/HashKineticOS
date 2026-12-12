/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* HKOS kernel layout: linked in the top 2 GiB (higher half), loaded at physical 0x2000000 (32 MiB, above OVMF boot-services data at 9-23.5 MiB) by the UEFI loader, which
 * reserves exactly this range. Each permission class gets its own 4 KiB
 * aligned segment so the kernel can enforce W^X with its own page tables. */
ENTRY(_start_phys)
KOFF = 0xFFFFFFFF80000000;
PHDRS {
    text   PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data   PT_LOAD FLAGS(6);
}
SECTIONS {
    . = 0xFFFFFFFF82000000;
    __kernel_start = .;
    .text : AT(ADDR(.text) - KOFF) ALIGN(4096) {
        __text_start = .;
        *(.text._start)
        *(.text .text.*)
        . = ALIGN(4096);
        __text_end = .;
    } :text
    .rodata : AT(ADDR(.rodata) - KOFF) ALIGN(4096) {
        __rodata_start = .;
        *(.rodata .rodata.*)
        *(.eh_frame_hdr) *(.eh_frame) *(.gcc_except_table*)
        *(.got .got.*)
        . = ALIGN(4096);
        __rodata_end = .;
    } :rodata
    .data : AT(ADDR(.data) - KOFF) ALIGN(4096) {
        __data_start = .;
        *(.data .data.*)
        *(.data.rel.ro .data.rel.ro.*)
    } :data
    .bss : AT(ADDR(.bss) - KOFF) ALIGN(4096) {
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(4096);
        __data_end = .;
    } :data
    __kernel_end = .;
    _start_phys = _start - KOFF;
    /DISCARD/ : { *(.comment) *(.note .note.*) }
}
