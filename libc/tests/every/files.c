/* Files: what is written, read, renamed and gone, on a volume of DuffOS. */

#include <errno.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "every.h"

static const char *const FIRST = "/tmp/every-1.txt";
static const char *const SECOND = "/tmp/every-2.txt";

/* Writes the same to a file, or to the output if that is none. */
static int formatted(FILE *file, const char *format, ...)
{
    va_list arguments;
    int count;
    va_start(arguments, format);
    count = file != NULL ? vfprintf(file, format, arguments) : vprintf(format, arguments);
    va_end(arguments);
    return count;
}

/* A hundred thousand lines, which go through the buffer in both directions. */
static void many_lines(void)
{
    char line[64], wanted[64];
    int index, good = 0;
    FILE *file = fopen(FIRST, "w");
    CHECK(file != NULL);
    if (file == NULL)
        return;
    CHECK(setvbuf(file, NULL, _IOFBF, 1 << 16) == 0);
    for (index = 0; index < 100000; index++)
        fprintf(file, "line %d of many\n", index);
    CHECK(fclose(file) == 0);
    file = fopen(FIRST, "r");
    CHECK(file != NULL);
    if (file == NULL)
        return;
    for (index = 0; fgets(line, sizeof line, file) != NULL; index++) {
        sprintf(wanted, "line %d of many\n", index);
        good += strcmp(line, wanted) == 0;
    }
    CHECK(index == 100000 && good == 100000 && feof(file) && !ferror(file));
    CHECK(fseek(file, -16, SEEK_END) == 0);
    CHECK(fgets(line, sizeof line, file) != NULL && strcmp(line, "e 99999 of many\n") == 0);
    CHECK(fclose(file) == 0);
}

void files(void)
{
    char room[100], name[L_tmpnam], other[L_tmpnam];
    int numbers[4] = {1, 2, 3, 4}, back[4];
    fpos_t place;
    FILE *file;

    errno = 0;
    CHECK(fopen("/tmp/no-such-file", "r") == NULL && errno == ENOENT);
    CHECK(strcmp(strerror(errno), "No such file or directory") == 0);
    CHECK(fopen("/no/such/folder/file", "w") == NULL);
    CHECK(isatty(STDERR_FILENO) == 0 && errno == ENOTTY && isatty(60) == 0 && errno == EBADF);

    file = fopen(FIRST, "w+");
    CHECK(file != NULL);
    if (file == NULL)
        return;
    CHECK(fputs("one\n", file) >= 0 && fputc('t', file) == 't' && putc('w', file) == 'w');
    CHECK(formatted(file, "%c %d\n", 'o', 2) == 4 && ftell(file) == 10);
    CHECK(fwrite(numbers, sizeof numbers[0], 4, file) == 4);
    CHECK(fflush(file) == 0);
    rewind(file);
    CHECK(fgetc(file) == 'o' && getc(file) == 'n' && ungetc('N', file) == 'N' && fgetc(file) == 'N');
    CHECK(fgets(room, sizeof room, file) != NULL && strcmp(room, "e\n") == 0);
    CHECK(fgetpos(file, &place) == 0);
    CHECK(fseek(file, 10, SEEK_SET) == 0 && fread(back, sizeof back[0], 4, file) == 4);
    CHECK(memcmp(numbers, back, sizeof back) == 0);
    CHECK(fread(back, 1, 1, file) == 0 && feof(file));
    clearerr(file);
    CHECK(!feof(file) && fsetpos(file, &place) == 0 && fgetc(file) == 't');
    /* From reading to writing in the middle of what was read ahead. */
    CHECK(fseek(file, 0, SEEK_CUR) == 0 && fputc('W', file) == 'W' && fclose(file) == 0);

    file = fopen(FIRST, "a+b");
    CHECK(file != NULL);
    if (file == NULL)
        return;
    CHECK(fputs("end", file) >= 0 && ftell(file) == 29);
    CHECK(fseek(file, 4, SEEK_SET) == 0 && fread(room, 1, 3, file) == 3 && memcmp(room, "tWo", 3) == 0);
    CHECK(fclose(file) == 0);
    file = fopen(FIRST, "a");
    CHECK(file != NULL && ftell(file) == 29 && fclose(file) == 0);
    CHECK(fopen(FIRST, "wx") == NULL && errno == EEXIST);

    remove(SECOND);
    CHECK(rename(FIRST, SECOND) == 0 && fopen(FIRST, "r") == NULL);
    file = freopen(FIRST, "w", fopen(SECOND, "r"));
    CHECK(file != NULL);
    if (file != NULL) {
        setbuf(file, NULL);
        CHECK(fputs("new", file) >= 0 && ferror(file) == 0 && fclose(file) == 0);
    }
    CHECK(remove(SECOND) == 0 && remove(SECOND) != 0 && errno == ENOENT);
    CHECK(remove(FIRST) == 0);

    file = tmpfile();
    CHECK(file != NULL);
    if (file != NULL) {
        CHECK(fputs("for a while", file) >= 0 && fseek(file, 4, SEEK_SET) == 0 && fgetc(file) == 'a');
        CHECK(fclose(file) == 0);
    }
    CHECK(tmpnam(name) == name && tmpnam(other) == other && strcmp(name, other) != 0 && fopen(name, "r") == NULL);
    many_lines();
    CHECK(remove(FIRST) == 0);

    CHECK(putchar('e') == 'e' && fputs("very: ", stdout) >= 0 && formatted(NULL, "the %s ", "output") == 11);
    CHECK(puts("is a file as well") >= 0);
    errno = EDOM;
    perror("every: what perror says");
    CHECK(fprintf(stderr, "every: %s has %d words\n", "stderr", 5) == 26);
}
