/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* Legacy BIOS loader: stage 1 = MBR at 0x7C00, stage 2 (32 KiB) at 0x7E00. */
ENTRY(stage1_start)
SECTIONS {
  . = 0x7c00;
  .stage1 : { KEEP(*(.stage1)) }
  . = 0x7e00;
  .stage2 : {
    KEEP(*(.hkheader))
    KEEP(*(.stage2))
    *(.stage2data)
    *(.text .text.*)
    *(.rodata .rodata.*)
    *(.data .data.*)
    *(.got .got.*)
  }
  .bss (NOLOAD) : { __bss_start = .; *(.bss .bss.*) *(COMMON) . = ALIGN(16); __bss_end = .; }
  /DISCARD/ : { *(.eh_frame*) *(.comment) *(.note*) }
}
ASSERT(SIZEOF(.stage1) <= 440, "stage 1 does not fit in the MBR");
ASSERT(__bss_start <= 0xfe00, "stage 2 is larger than 32 KiB");
ASSERT(__bss_end <= 0x20000, "loader data overlaps the disk bounce buffer");
