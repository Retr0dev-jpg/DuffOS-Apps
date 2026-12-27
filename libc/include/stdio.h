/* The C library of DuffOS: files, and text that is put together. */

#ifndef DUFFOS_STDIO_H
#define DUFFOS_STDIO_H

#include <stddef.h>

#if __LDBL_MANT_DIG__ != __DBL_MANT_DIG__
#error "The C library of DuffOS has no other long double than double: compile with -mlong-double-64."
#endif

typedef struct duffos_file FILE;
typedef long fpos_t;

#define EOF (-1)
#define BUFSIZ 8192
/* A program has 64 handles, those of its input, its output and its errors among them. */
#define FOPEN_MAX 64
#define FILENAME_MAX 4096
#define L_tmpnam 32
#define TMP_MAX 238328
#define _IOFBF 0
#define _IOLBF 1
#define _IONBF 2
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2

extern FILE *const stdin;
extern FILE *const stdout;
extern FILE *const stderr;
#define stdin stdin
#define stdout stdout
#define stderr stderr

FILE *fopen(const char *__restrict path, const char *__restrict mode);
FILE *freopen(const char *__restrict path, const char *__restrict mode, FILE *__restrict file);
int fclose(FILE *file);
int fflush(FILE *file);
FILE *tmpfile(void);
/* Has the Command Prompt run a command while this program goes on, which reads what that writes ("r") or writes
   what that reads ("w"). `pclose` waits for its end and answers like `system`. Without that the command goes on
   when this program has ended by itself; when something else has ended this program, the command is ended too. */
FILE *popen(const char *command, const char *mode);
int pclose(FILE *file);
char *tmpnam(char *name);
int remove(const char *path);
int rename(const char *from, const char *to);

/* The library takes memory of its own of the size that is given here; it does not use `memory`. */
int setvbuf(FILE *__restrict file, char *__restrict memory, int how, size_t bytes);
void setbuf(FILE *__restrict file, char *__restrict memory);

size_t fread(void *__restrict to, size_t bytes, size_t count, FILE *__restrict file);
size_t fwrite(const void *__restrict from, size_t bytes, size_t count, FILE *__restrict file);
int fgetc(FILE *file);
int getc(FILE *file);
int getchar(void);
int ungetc(int character, FILE *file);
char *fgets(char *__restrict to, int bytes, FILE *__restrict file);
int fputc(int character, FILE *file);
int putc(int character, FILE *file);
int putchar(int character);
int fputs(const char *__restrict text, FILE *__restrict file);
int puts(const char *text);

int fseek(FILE *file, long distance, int from);
long ftell(FILE *file);
void rewind(FILE *file);
int fgetpos(FILE *__restrict file, fpos_t *__restrict place);
int fsetpos(FILE *file, const fpos_t *place);

int feof(FILE *file);
int ferror(FILE *file);
void clearerr(FILE *file);
void perror(const char *text);

int printf(const char *__restrict format, ...) __attribute__((__format__(__printf__, 1, 2)));
int fprintf(FILE *__restrict file, const char *__restrict format, ...) __attribute__((__format__(__printf__, 2, 3)));
int sprintf(char *__restrict to, const char *__restrict format, ...) __attribute__((__format__(__printf__, 2, 3)));
int snprintf(char *__restrict to, size_t bytes, const char *__restrict format, ...)
    __attribute__((__format__(__printf__, 3, 4)));
int vprintf(const char *__restrict format, __builtin_va_list arguments) __attribute__((__format__(__printf__, 1, 0)));
int vfprintf(FILE *__restrict file, const char *__restrict format, __builtin_va_list arguments)
    __attribute__((__format__(__printf__, 2, 0)));
int vsprintf(char *__restrict to, const char *__restrict format, __builtin_va_list arguments)
    __attribute__((__format__(__printf__, 2, 0)));
int vsnprintf(char *__restrict to, size_t bytes, const char *__restrict format, __builtin_va_list arguments)
    __attribute__((__format__(__printf__, 3, 0)));

#endif
