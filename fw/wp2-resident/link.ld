MEMORY { RESIDENT (rwx) : ORIGIN = 0, LENGTH = 0x2000 }

ENTRY(resident_motion)

SECTIONS
{
  .entry : { KEEP(*(.entry)) } > RESIDENT
  .text : { *(.text .text.*) } > RESIDENT
  .rodata : { *(.rodata .rodata.*) } > RESIDENT
  .data : { *(.data .data.*) *(.bss .bss.* COMMON) } > RESIDENT
  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.* .ARM.extab .ARM.extab.*) }
}

ASSERT(ADDR(.entry) == 0 && SIZEOF(.entry) > 0, "resident_motion must come first");
