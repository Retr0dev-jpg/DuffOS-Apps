/* Texts, characters, memory, sorting, jumping, signals, dates and what surrounds a program. */

#include <ctype.h>
#include <errno.h>
#include <limits.h>
#include <locale.h>
#include <setjmp.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "every.h"

void texts(void)
{
    char room[64], other[64];
    char list[] = "one, two;three";
    const char *text = "a text about texts";

    CHECK(strlen(text) == 18 && strcpy(room, text) == room && strcmp(room, text) == 0);
    CHECK(strcat(room, "!") == room && strncat(room, "abc", 2) == room && strcmp(room, "a text about texts!ab") == 0);
    CHECK(strncpy(room, "xy", 5) == room && room[4] == 0 && strncmp(room, "xz", 1) == 0 && strcmp("a", "b") < 0);
    CHECK(strchr(text, 't') == text + 2 && strrchr(text, 't') == text + 16 && strchr(text, 'z') == NULL);
    CHECK(strstr(text, "text") == text + 2 && strstr(text, "texts") == text + 13 && strstr(text, "x!") == NULL);
    CHECK(strspn(text, "a tex") == 8 && strcspn(text, "ub") == 8 && strpbrk(text, "bo") == text + 8);
    CHECK(strcmp(strtok(list, ",; "), "one") == 0 && strcmp(strtok(NULL, ",; "), "two") == 0);
    CHECK(strcmp(strtok(NULL, ",; "), "three") == 0 && strtok(NULL, ",; ") == NULL);
    CHECK(memset(room, 7, 64) == room && memcpy(room, "0123456789", 10) == room);
    CHECK(memmove(room + 2, room, 8) == room + 2 && memcmp(room, "0101234567\7", 11) == 0);
    CHECK(memchr(room, '7', 64) == room + 9 && memchr(room, 'x', 64) == NULL);
    CHECK(strcoll("a", "b") < 0 && strxfrm(other, "same", sizeof other) == 4 && strcmp(other, "same") == 0);
}

void characters(void)
{
    int character, letters = 0, digits = 0, signs = 0, blanks = 0, others = 0;
    for (character = -1; character < 256; character++) {
        CHECK(!isalnum(character) == !(isalpha(character) || isdigit(character)));
        CHECK(!isgraph(character) == !(isalnum(character) || ispunct(character)));
        CHECK(!isalpha(character) == !(isupper(character) || islower(character)));
        CHECK(!isprint(character) == !(isgraph(character) || character == ' '));
        letters += isalpha(character) != 0;
        digits += isxdigit(character) != 0;
        signs += ispunct(character) != 0;
        blanks += isspace(character) != 0;
        others += iscntrl(character) != 0;
    }
    CHECK(letters == 52 && digits == 22 && signs == 32 && blanks == 6 && others == 33);
    CHECK(isblank('\t') && !isblank('\n') && tolower('A') == 'a' && toupper('z') == 'Z' && toupper('1') == '1');
}

/* Things of many sizes that come and go, as an interpreter has them. */
static void many_things(void)
{
    enum { PLACES = 5000 };
    static unsigned char *things[PLACES];
    static size_t sizes[PLACES];
    int turn, wrong = 0;
    size_t at;
    srand(1);
    for (turn = 0; turn < 300000; turn++) {
        int place = rand() % PLACES;
        size_t bytes = 1 + rand() % (turn % 50 == 0 ? 20000 : 200);
        if (things[place] != NULL) {
            for (at = 0; at < sizes[place]; at += 97)
                wrong += things[place][at] != (unsigned char)place;
            if (turn % 3 != 0) {
                free(things[place]);
                things[place] = NULL;
                continue;
            }
        }
        things[place] = realloc(things[place], bytes);
        if (things[place] == NULL) {
            wrong += 1;
            continue;
        }
        sizes[place] = bytes;
        memset(things[place], place, bytes);
    }
    for (at = 0; at < PLACES; at++)
        free(things[at]);
    CHECK(wrong == 0);
}

/* One for each thread, of which there is one. */
static _Thread_local int own = 5;
static _Thread_local char own_room[100];

/* Puts so many times 16 KiB on the stack. */
static int on_the_stack(int deep)
{
    volatile char room[16384];
    room[0] = 1;
    room[sizeof room - 1] = 0;
    return deep == 0 ? 0 : on_the_stack(deep - 1) + room[0] + room[sizeof room - 1];
}

void memory(void)
{
    char *memory = malloc(100);
    int *numbers = calloc(1000, sizeof *numbers);
    void *aligned = aligned_alloc(4096, 8192);
    /* So that the compiler does not decide by itself that there is memory. */
    void *volatile none;
    int index, sum = 0;

    CHECK(memory != NULL && (uintptr_t)memory % 16 == 0 && numbers != NULL);
    for (index = 0; index < 1000; index++)
        sum += numbers[index];
    CHECK(sum == 0);
    strcpy(memory, "stays");
    memory = realloc(memory, 100000);
    CHECK(memory != NULL && strcmp(memory, "stays") == 0);
    CHECK(aligned != NULL && (uintptr_t)aligned % 4096 == 0);
    free(memory);
    free(numbers);
    free(aligned);
    free(NULL);
    errno = 0;
    none = malloc(SIZE_MAX / 2);
    CHECK(none == NULL && errno == ENOMEM);
    CHECK(own == 5 && own_room[99] == 0);
    own += 1;
    own_room[99] = 1;
    CHECK(own == 6 && own_room[99] == 1);
    many_things();
    /* More than the first stack of a program has, and nearly as much as there is. */
    CHECK(on_the_stack(60) == 60);
}

static int by_length(const void *one, const void *other)
{
    size_t first = strlen(*(const char *const *)one), second = strlen(*(const char *const *)other);
    return first < second ? -1 : first > second;
}

static int by_value(const void *one, const void *other)
{
    int first = *(const int *)one, second = *(const int *)other;
    return first < second ? -1 : first > second;
}

void sorting(void)
{
    const char *names[] = {"Bruno", "Eve", "Anna", "", "somebody"};
    static int numbers[20000];
    int index, wanted = 1234567, good = 1;
    qsort(names, 5, sizeof names[0], by_length);
    CHECK(strcmp(names[0], "") == 0 && strcmp(names[1], "Eve") == 0 && strcmp(names[4], "somebody") == 0);
    for (index = 0; index < 20000; index++)
        numbers[index] = rand();
    numbers[777] = wanted;
    qsort(numbers, 20000, sizeof numbers[0], by_value);
    for (index = 1; index < 20000; index++)
        good &= numbers[index - 1] <= numbers[index];
    CHECK(good);
    int *found = bsearch(&wanted, numbers, 20000, sizeof numbers[0], by_value);
    CHECK(found != NULL && *found == wanted);
}

static jmp_buf back;

static void leave(int deep, int value)
{
    volatile char room[100];
    room[deep] = 1;
    if (deep == 0)
        longjmp(back, value);
    leave(deep - 1, value);
    room[deep] = 2;
}

void jumping(void)
{
    volatile int turns = 0;
    volatile double kept = 0.5;
    switch (setjmp(back)) {
    case 0:
        leave(50, 7);
        break;
    case 7:
        turns += 1;
        kept *= 3;
        leave(3, 0);
        break;
    case 1:
        turns += 1;
        break;
    default:
        turns = 100;
    }
    CHECK(turns == 2 && kept == 1.5);
}

static volatile sig_atomic_t caught;

static void catch(int number)
{
    caught = caught * 100 + number;
}

void signals(void)
{
    CHECK(signal(SIGINT, catch) == SIG_DFL && raise(SIGINT) == 0 && caught == SIGINT);
    CHECK(signal(SIGINT, SIG_IGN) == catch && raise(SIGINT) == 0 && caught == SIGINT);
    CHECK(signal(SIGINT, SIG_DFL) == SIG_IGN);
    errno = 0;
    CHECK(signal(99, catch) == SIG_ERR && errno == EINVAL);
}

void dates(void)
{
    char room[100];
    time_t moment = 1798326840, now = time(NULL), same;
    struct tm *date = gmtime(&moment), copy;
    clock_t start = clock();

    CHECK(date->tm_year == 126 && date->tm_mon == 11 && date->tm_mday == 26 && date->tm_yday == 359 && date->tm_wday == 6);
    CHECK(strftime(room, sizeof room, "%Y-%m-%d %H:%M:%S %A %B %j %%", date) > 0);
    CHECK(strcmp(room, "2026-12-26 23:14:00 Saturday December 360 %") == 0);
    CHECK(strcmp(asctime(date), "Sat Dec 26 23:14:00 2026\n") == 0);
    CHECK(strftime(room, 5, "%Y-%m", date) == 0);
    /* The clock of the machine: some time after this was written. */
    CHECK(now > 1700000000 && time(&same) >= now && same >= now);
    copy = *localtime(&now);
    CHECK(mktime(&copy) == now && strlen(ctime(&now)) == 25);
    copy.tm_mday += 40;
    copy.tm_isdst = -1;
    CHECK(difftime(mktime(&copy), now) == 40 * 86400.0 && copy.tm_mday <= 31);
    CHECK(start >= 0 && clock() >= start && start < 600 * CLOCKS_PER_SEC);
}

/* Commands that run beside this program, one in front of it and one behind it, and both at a time. */
static void commands(void)
{
    char line[64];
    int count = 0;
    FILE *numbers = popen("seq 20000", "r"), *lines;

    CHECK(numbers != NULL);
    lines = popen("sort -n -r | head -n 1 > /tmp/every-4.txt; exit 4", "w");
    CHECK(lines != NULL);
    if (numbers == NULL || lines == NULL)
        return;
    while (fgets(line, sizeof line, numbers) != NULL) {
        count++;
        fputs(line, lines);
    }
    CHECK(count == 20000 && feof(numbers) && !ferror(lines));
    CHECK(pclose(numbers) == 0);
    CHECK(pclose(lines) == 4);
    lines = fopen("/tmp/every-4.txt", "r");
    CHECK(lines != NULL && fgets(line, sizeof line, lines) != NULL && strcmp(line, "20000\n") == 0);
    CHECK(lines != NULL && fclose(lines) == 0 && remove("/tmp/every-4.txt") == 0);
}

void surroundings(const char *program)
{
    static const struct {
        const char *how;
        int code;
    } ends[] = {{"early", 3}, {"exit", 7}, {"abort", 134}, {"assert", 134}, {"signal", 143}, {"free", 134}};
    char command[200];
    size_t index;

    CHECK(strcmp(setlocale(LC_ALL, ""), "C") == 0 && setlocale(LC_NUMERIC, "it_IT") == NULL);
    CHECK(strcmp(localeconv()->decimal_point, ".") == 0 && localeconv()->frac_digits == CHAR_MAX);
    CHECK(getenv("") == NULL && getenv("NOBODY_HAS_THIS") == NULL);
    CHECK(system(NULL) != 0);
    fflush(stdout);
    CHECK(system("echo every: this is the prompt > /tmp/every-3.txt; cat /tmp/every-3.txt; rm /tmp/every-3.txt") == 0);
    for (index = 0; index < sizeof ends / sizeof ends[0]; index++) {
        int code;
        snprintf(command, sizeof command, "%s %s", program, ends[index].how);
        fflush(stdout);
        code = system(command);
        if (code != ends[index].code)
            printf("every: %s has ended with %d\n", command, code);
        CHECK(code == ends[index].code);
    }
    CHECK(system("/no/such/program.app") != 0);
    commands();
}
