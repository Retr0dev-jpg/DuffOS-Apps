/* The C library of DuffOS: of what POSIX has beyond C, only this so far. */

#ifndef DUFFOS_UNISTD_H
#define DUFFOS_UNISTD_H

#define STDIN_FILENO 0
#define STDOUT_FILENO 1
#define STDERR_FILENO 2

/* Whether somebody types what comes out of this handle. Where the output of a program is shown it cannot
   find out: that is for whoever has started it. */
int isatty(int handle);

#endif
