/* The C library of DuffOS: signals. The numbers are those of Linux.

   Nothing but raise() and abort() ever sends one. DuffOS ends a program from outside (with Ctrl+C at
   the prompt, or in the Task Manager), and it ends one that divides by zero or reads where it has
   nothing, but it does not call a function of the program for it. */

#ifndef DUFFOS_SIGNAL_H
#define DUFFOS_SIGNAL_H

typedef int sig_atomic_t;

#define SIGINT 2
#define SIGILL 4
#define SIGABRT 6
#define SIGFPE 8
#define SIGSEGV 11
#define SIGTERM 15

#define SIG_DFL ((void (*)(int))0)
#define SIG_IGN ((void (*)(int))1)
#define SIG_ERR ((void (*)(int))-1)

void (*signal(int number, void (*handler)(int)))(int);
int raise(int number);

#endif
