/* A program that calls every function of the C library of DuffOS, and says what is not as it should be.
   What each of them does in every corner is tested where the library is built; this is to show that all of it
   works when it is C that calls it, and on DuffOS. */

#include <assert.h>
#include <errno.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "every.h"

static int checks;
static int mistakes;

void check(int is_so, const char *file, int line, const char *what)
{
    checks += 1;
    if (!is_so) {
        mistakes += 1;
        printf("every: NOT AS IT SHOULD BE, %s:%d: %s\n", file, line, what);
    }
}

/* Runs a part and says what came of it. */
static void part(const char *name, void (*run)(void))
{
    int before = mistakes;
    run();
    if (mistakes == before)
        printf("every: %s: good\n", name);
}

static const char *program;

static void around(void)
{
    surroundings(program);
}

static void first_at_the_end(void)
{
    puts("every: and this is the last line.");
}

static void second_at_the_end(void)
{
    puts("every: at the end the functions for it are called.");
}

/* Says what is typed, until there is no more. */
static int listen(void)
{
    char line[80];
    int count = 0;
    CHECK(isatty(STDIN_FILENO) == 1);
    printf("What is your name? ");
    while (fgets(line, sizeof line, stdin) != NULL) {
        line[strcspn(line, "\n")] = 0;
        count += 1;
        printf("Hello %s, you are number %d.\nAnd yours? ", line, count);
    }
    printf("Those were %d.\n", count);
    return mistakes != 0 || ferror(stdin) || !feof(stdin) || getchar() != EOF;
}

/* What ends in the middle, for the part about what surrounds a program, which starts these. */
static int end_early(const char *how)
{
    if (strcmp(how, "assert") == 0)
        assert(mistakes == 1);
    if (strcmp(how, "abort") == 0)
        abort();
    if (strcmp(how, "signal") == 0)
        raise(SIGTERM);
    if (strcmp(how, "exit") == 0)
        _Exit(7);
    if (strcmp(how, "free") == 0) {
        char *memory = malloc(10);
        char *volatile again = memory;
        free(memory);
        free(again);
    }
    return 3;
}

/* What it was given besides the words: the variables EVER and EVERY, of which one begins as the other does. */
static int given(void)
{
    const char *shorter = getenv("EVER"), *longer = getenv("EVERY");

    printf("every: EVER is \"%s\", EVERY is \"%s\"\n", shorter ? shorter : "nothing", longer ? longer : "nothing");
    return 0;
}

int main(int argc, char **argv)
{
    program = argv[0];
    if (argc > 1 && strcmp(argv[1], "listen") == 0)
        return listen();
    if (argc > 1 && strcmp(argv[1], "given") == 0)
        return given();
    if (argc > 1)
        return end_early(argv[1]);
    CHECK(argv[argc] == NULL);
    part("texts", texts);
    part("characters", characters);
    part("memory", memory);
    part("sorting", sorting);
    part("whole numbers", whole_numbers);
    part("floating-point numbers", floating_point);
    part("printf", printing);
    part("files", files);
    part("jumping", jumping);
    part("signals", signals);
    part("dates", dates);
    part("what surrounds the program", around);
    printf("every: %d checks, %d mistakes\n", checks, mistakes);
    CHECK(atexit(first_at_the_end) == 0);
    CHECK(atexit(second_at_the_end) == 0);
    return mistakes != 0;
}
