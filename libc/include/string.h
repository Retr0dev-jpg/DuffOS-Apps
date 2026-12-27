/* The C library of DuffOS: rows of bytes, and texts that end with a zero byte. */

#ifndef DUFFOS_STRING_H
#define DUFFOS_STRING_H

#include <stddef.h>

void *memcpy(void *__restrict to, const void *__restrict from, size_t count);
void *memmove(void *to, const void *from, size_t count);
void *memset(void *to, int byte, size_t count);
int memcmp(const void *one, const void *other, size_t count);
void *memchr(const void *in, int byte, size_t count);

size_t strlen(const char *text);
char *strcpy(char *__restrict to, const char *__restrict from);
char *strncpy(char *__restrict to, const char *__restrict from, size_t count);
char *strcat(char *__restrict to, const char *__restrict from);
char *strncat(char *__restrict to, const char *__restrict from, size_t count);
int strcmp(const char *one, const char *other);
int strncmp(const char *one, const char *other, size_t count);
int strcoll(const char *one, const char *other);
size_t strxfrm(char *__restrict to, const char *__restrict from, size_t count);
char *strchr(const char *in, int character);
char *strrchr(const char *in, int character);
size_t strspn(const char *text, const char *of);
size_t strcspn(const char *text, const char *until);
char *strpbrk(const char *in, const char *any);
char *strstr(const char *in, const char *text);
char *strtok(char *__restrict text, const char *__restrict between);

/* In English, whatever language the user has: setlocale() knows no other. */
char *strerror(int number);

#endif
