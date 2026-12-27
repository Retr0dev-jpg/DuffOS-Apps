/* The C library of DuffOS: the time, and dates. */

#ifndef DUFFOS_TIME_H
#define DUFFOS_TIME_H

#include <stddef.h>

typedef long time_t;
typedef long clock_t;

#define CLOCKS_PER_SEC ((clock_t)1000000)

struct tm {
    int tm_sec;
    int tm_min;
    int tm_hour;
    int tm_mday;
    int tm_mon;
    int tm_year;
    int tm_wday;
    int tm_yday;
    /* Whether it is summer time. Less than 0 has `mktime` find that out. */
    int tm_isdst;
    /* Seconds that the clock is ahead of universal time, and what the zone is called. */
    long tm_gmtoff;
    const char *tm_zone;
};

/* How long the program has run, by the clock on the wall: a program is not told how much of the
   processor it had. */
clock_t clock(void);
time_t time(time_t *result);
double difftime(time_t end, time_t start);
time_t mktime(struct tm *date);
struct tm *gmtime(const time_t *moment);
struct tm *localtime(const time_t *moment);
char *asctime(const struct tm *date);
char *ctime(const time_t *moment);
size_t strftime(char *__restrict to, size_t bytes, const char *__restrict format, const struct tm *__restrict date);

#endif
