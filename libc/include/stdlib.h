/* The C library of DuffOS: memory, numbers in texts, sorting, and the end of the program. */

#ifndef DUFFOS_STDLIB_H
#define DUFFOS_STDLIB_H

#include <stddef.h>

#if __LDBL_MANT_DIG__ != __DBL_MANT_DIG__
#error "The C library of DuffOS has no other long double than double: compile with -mlong-double-64."
#endif

#define EXIT_SUCCESS 0
#define EXIT_FAILURE 1
#define RAND_MAX 2147483647
#define MB_CUR_MAX 1

typedef struct {
    int quot;
    int rem;
} div_t;
typedef struct {
    long quot;
    long rem;
} ldiv_t;
typedef struct {
    long long quot;
    long long rem;
} lldiv_t;

/* What malloc() gives begins at a multiple of 16. */
void *malloc(size_t bytes) __attribute__((__malloc__));
void *calloc(size_t count, size_t bytes) __attribute__((__malloc__));
void *realloc(void *memory, size_t bytes);
void *aligned_alloc(size_t alignment, size_t bytes) __attribute__((__malloc__));
void free(void *memory);

double atof(const char *text);
int atoi(const char *text);
long atol(const char *text);
long long atoll(const char *text);
double strtod(const char *__restrict text, char **__restrict end);
float strtof(const char *__restrict text, char **__restrict end);
long double strtold(const char *__restrict text, char **__restrict end);
long strtol(const char *__restrict text, char **__restrict end, int base);
unsigned long strtoul(const char *__restrict text, char **__restrict end, int base);
long long strtoll(const char *__restrict text, char **__restrict end, int base);
unsigned long long strtoull(const char *__restrict text, char **__restrict end, int base);

int rand(void);
void srand(unsigned int seed);

void qsort(void *start, size_t count, size_t bytes, int (*compare)(const void *, const void *));
void *bsearch(const void *wanted, const void *start, size_t count, size_t bytes,
    int (*compare)(const void *, const void *));

int abs(int number);
long labs(long number);
long long llabs(long long number);
div_t div(int number, int by);
ldiv_t ldiv(long number, long by);
lldiv_t lldiv(long long number, long long by);

char *getenv(const char *name);
/* Has the Command Prompt do this (`prompt.app -c`), with the input and the output of this program, and
   answers with the code it ends with, or -1 if it could not be started. With NULL: whether there is one. */
int system(const char *command);

int atexit(void (*function)(void));
void exit(int code) __attribute__((__noreturn__));
void _Exit(int code) __attribute__((__noreturn__));
void abort(void) __attribute__((__noreturn__));

#endif
