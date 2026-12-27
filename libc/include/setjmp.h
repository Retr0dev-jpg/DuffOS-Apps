/* The C library of DuffOS: going back to a place that a function has been at before. */

#ifndef DUFFOS_SETJMP_H
#define DUFFOS_SETJMP_H

/* rbx, rbp, r12 to r15, the stack pointer, and where to go on. */
typedef long jmp_buf[8];

/* The compiler has to know that this one can come back twice. */
int setjmp(jmp_buf place) __attribute__((__returns_twice__));
#define setjmp setjmp
void longjmp(jmp_buf place, int value) __attribute__((__noreturn__));

#endif
