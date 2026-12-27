/* Whole numbers, floating-point numbers, and how they are written and read. */

#include <errno.h>
#include <limits.h>
#include <math.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "every.h"

void whole_numbers(void)
{
    char *end;
    int first;
    div_t parts = div(-17, 5);
    ldiv_t long_parts = ldiv(17L, -5L);
    lldiv_t longer_parts = lldiv(1LL << 40, 3LL);

    CHECK(abs(-5) == 5 && labs(-5L) == 5 && llabs(LLONG_MIN + 1) == LLONG_MAX);
    CHECK(parts.quot == -3 && parts.rem == -2);
    CHECK(long_parts.quot == -3 && long_parts.rem == 2);
    CHECK(longer_parts.quot * 3 + longer_parts.rem == 1LL << 40);
    CHECK(atoi(" -42 of them") == -42 && atol("123456789012") == 123456789012L && atoll("7") == 7);
    CHECK(strtol("0x1F;", &end, 0) == 31 && *end == ';');
    CHECK(strtoll("-777", &end, 8) == -0777 && *end == 0);
    CHECK(strtoul("ffffffffffffffff", NULL, 16) == ULONG_MAX);
    errno = 0;
    CHECK(strtoull("18446744073709551616", NULL, 10) == ULLONG_MAX && errno == ERANGE);
    srand(7);
    first = rand();
    CHECK(first >= 0 && first <= RAND_MAX);
    CHECK(rand() != first);
    srand(7);
    CHECK(rand() == first);
}

/* Whether two numbers are the same but for a few of the last bits. */
static int near(double found, double wanted)
{
    return fabs(found - wanted) <= 4 * 2.220446049250313e-16 * fabs(wanted);
}

/* From here on the compiler does not know the number, and has to call the function. */
static double hidden(double value)
{
    volatile double place = value;
    return place;
}

/* The same function for the other two kinds of numbers: `long double` is a `double` here, and a `float` is as near as it
   can be. */
#define ALSO(name, value) \
    CHECK(name##l(hidden(value)) == name(hidden(value)) && fabs(name##f((float)hidden(value)) - name((float)hidden(value))) < 2e-6)
#define ALSO_OF_TWO(name, x, y) \
    CHECK(name##l(hidden(x), hidden(y)) == name(hidden(x), hidden(y)) \
          && fabs(name##f((float)hidden(x), (float)hidden(y)) - name((float)hidden(x), (float)hidden(y))) < 2e-6)

static void other_kinds(void)
{
    float single;
    long double longer;
    int power, other;

    ALSO(acos, 0.3);
    ALSO(asin, 0.3);
    ALSO(atan, 0.3);
    ALSO(cos, 0.3);
    ALSO(sin, 0.3);
    ALSO(tan, 0.3);
    ALSO(acosh, 1.3);
    ALSO(asinh, 0.3);
    ALSO(atanh, 0.3);
    ALSO(cosh, 0.3);
    ALSO(sinh, 0.3);
    ALSO(tanh, 0.3);
    ALSO(exp, 0.3);
    ALSO(exp2, 0.3);
    ALSO(expm1, 0.3);
    ALSO(log, 1.3);
    ALSO(log10, 1.3);
    ALSO(log1p, 1.3);
    ALSO(log2, 1.3);
    ALSO(cbrt, 1.3);
    ALSO(fabs, -1.3);
    ALSO(sqrt, 1.3);
    ALSO(erf, 0.3);
    ALSO(erfc, 0.3);
    ALSO(lgamma, 2.3);
    ALSO(tgamma, 2.3);
    ALSO(ceil, 1.3);
    ALSO(floor, 1.3);
    ALSO(nearbyint, 1.3);
    ALSO(rint, 1.3);
    ALSO(round, 1.3);
    ALSO(trunc, 1.3);
    ALSO(logb, 9.3);
    ALSO_OF_TWO(atan2, 1.3, 0.3);
    ALSO_OF_TWO(copysign, 1.3, -0.3);
    ALSO_OF_TWO(fdim, 1.3, 0.3);
    ALSO_OF_TWO(fmax, 1.3, 0.3);
    ALSO_OF_TWO(fmin, 1.3, 0.3);
    ALSO_OF_TWO(fmod, 1.3, 0.3);
    ALSO_OF_TWO(hypot, 1.3, 0.3);
    ALSO_OF_TWO(nextafter, 1.3, 0.3);
    ALSO_OF_TWO(nexttoward, 1.3, 0.3);
    ALSO_OF_TWO(pow, 1.3, 0.3);
    ALSO_OF_TWO(remainder, 1.3, 0.3);
    CHECK(fmaf(2, 3, 4) == 10 && fmal(hidden(2), 3, 4) == 10);
    CHECK(frexpf(10, &power) == 0.625f && power == 4 && frexpl(hidden(10), &power) == 0.625 && power == 4);
    CHECK(ldexpf(0.625f, 4) == 10 && ldexpl(hidden(0.625), 4) == 10);
    CHECK(scalbnf(3, 2) == 12 && scalbnl(hidden(3), 2) == 12 && scalblnf(3, 2) == 12 && scalblnl(hidden(3), 2) == 12);
    CHECK(modff(-3.25f, &single) == -0.25f && single == -3 && modfl(hidden(-3.25), &longer) == -0.25 && longer == -3);
    CHECK(remquof(7, 2, &power) == -1 && remquol(hidden(7), 2, &other) == -1 && (power & 7) == 4 && (other & 7) == 4);
    CHECK(isnan(nanf("")) && isnan(nanl("")) && ilogbf(10) == 3 && ilogbl(hidden(10)) == 3);
    CHECK(lrintf(2.5f) == 2 && lrintl(hidden(2.5)) == 2 && llrintf(2.5f) == 2 && llrintl(hidden(2.5)) == 2);
    CHECK(lroundf(2.5f) == 3 && lroundl(hidden(2.5)) == 3 && llroundf(2.5f) == 3 && llroundl(hidden(2.5)) == 3);
}

void floating_point(void)
{
    double whole;
    float single;
    long double longer;
    int power;
    char *end;

    CHECK(sizeof(long double) == 8);
    CHECK(near(sin(hidden(1)), 0.8414709848078965) && near(cos(hidden(1)), 0.5403023058681398));
    CHECK(near(tan(hidden(1)), 1.5574077246549023) && near(atan(hidden(1)), 0.7853981633974483));
    CHECK(near(asin(hidden(0.5)), 0.5235987755982989) && near(acos(hidden(0.5)), 1.0471975511965979));
    CHECK(near(atan2(hidden(-1), -1), -2.356194490192345) && near(hypot(hidden(3), 4), 5));
    CHECK(near(sinh(hidden(1)), 1.1752011936438014) && near(cosh(hidden(1)), 1.5430806348152437));
    CHECK(near(tanh(hidden(1)), 0.7615941559557649) && near(asinh(sinh(hidden(2))), 2));
    CHECK(near(acosh(cosh(hidden(2))), 2) && near(atanh(tanh(hidden(0.5))), 0.5));
    CHECK(near(exp(hidden(1)), 2.718281828459045) && near(expm1(hidden(1e-10)), 1.00000000005e-10));
    CHECK(near(log(hidden(10)), 2.302585092994046) && near(log1p(hidden(1e-10)), 9.9999999995e-11));
    CHECK(near(log10(hidden(1000)), 3) && log2(hidden(8)) == 3 && exp2(hidden(-2)) == 0.25);
    CHECK(near(pow(hidden(2), 0.5), 1.4142135623730951) && sqrt(hidden(2.25)) == 1.5 && near(cbrt(hidden(27)), 3));
    CHECK(near(erf(hidden(0.5)), 0.5204998778130465) && near(erfc(hidden(0.5)), 0.4795001221869535));
    CHECK(near(tgamma(hidden(5)), 24) && near(lgamma(hidden(10)), 12.801827480081469));
    CHECK(floor(hidden(-1.5)) == -2 && ceil(hidden(-1.5)) == -1 && trunc(hidden(-1.5)) == -1);
    CHECK(round(hidden(2.5)) == 3 && rint(hidden(2.5)) == 2 && nearbyint(hidden(3.5)) == 4);
    CHECK(lround(hidden(-2.5)) == -3 && lrint(hidden(2.5)) == 2 && llround(hidden(1e15)) == 1000000000000000);
    CHECK(llrint(hidden(-3.5)) == -4);
    CHECK(fmod(hidden(-7), 3) == -1 && remainder(hidden(7), 4) == -1 && fdim(hidden(5), 3) == 2);
    CHECK(fmax(hidden(1), NAN) == 1 && fmin(hidden(1), -2) == -2 && fma(hidden(2), 3, 4) == 10);
    CHECK(copysign(hidden(3), -0.0) == -3 && signbit(copysign(0.0, -1.0)));
    CHECK(nextafter(hidden(1), 2) > 1 && nexttoward(hidden(1), 0.0L) < 1);
    CHECK(frexp(hidden(10), &power) == 0.625 && power == 4 && ldexp(hidden(0.625), 4) == 10);
    CHECK(scalbn(hidden(3), 2) == 12 && scalbln(hidden(3), -1L) == 1.5 && ilogb(hidden(10)) == 3 && logb(hidden(0.1)) == -4);
    CHECK(modf(hidden(-3.25), &whole) == -0.25 && whole == -3);
    CHECK(remquo(hidden(7), 2, &power) == -1 && (power & 7) == 4);
    CHECK(sinf((float)hidden(1)) == 0.841470984807896506f && sqrtl((long double)hidden(16)) == 4);
    CHECK(isnan(nan("")) && isinf(HUGE_VAL) && !isfinite(INFINITY) && isnormal(1.0) && fpclassify(0.0) == FP_ZERO);
    errno = 0;
    CHECK(isnan(sqrt(hidden(-1))) && errno == EDOM);
    errno = 0;
    CHECK(isinf(exp(hidden(1000))) && errno == ERANGE);

    other_kinds();

    CHECK(strtod("  -1.5e3x", &end) == -1500 && *end == 'x');
    single = strtof("0.1", NULL);
    CHECK(single == 0.1f);
    longer = strtold("0x1.8p1", &end);
    CHECK(longer == 3 && *end == 0);
    CHECK(atof("2.5 or so") == 2.5);
    errno = 0;
    CHECK(isinf(strtod("1e999", NULL)) && errno == ERANGE);
}

/* Hands its arguments on, as the functions for messages do that many programs have. */
static int message(char *to, size_t bytes, const char *format, ...)
{
    va_list arguments, again;
    int count, second;
    va_start(arguments, format);
    va_copy(again, arguments);
    count = vsnprintf(to, bytes, format, arguments);
    second = vsnprintf(NULL, 0, format, again);
    va_end(again);
    va_end(arguments);
    return count == second ? count : -1;
}

/* The same, and it takes some of them itself. */
static double sum(int count, ...)
{
    va_list arguments;
    double all = 0;
    int index;
    va_start(arguments, count);
    for (index = 0; index < count; index++)
        all += index % 2 == 0 ? va_arg(arguments, int) : va_arg(arguments, double);
    va_end(arguments);
    return all;
}

/* Into memory whose size only the caller knows. */
static int without_a_limit(char *to, const char *format, ...)
{
    va_list arguments;
    int count;
    va_start(arguments, format);
    count = vsprintf(to, format, arguments);
    va_end(arguments);
    return count;
}

static int said(const char *found, const char *wanted)
{
    if (strcmp(found, wanted) == 0)
        return 1;
    printf("every: found \"%s\" and not \"%s\"\n", found, wanted);
    return 0;
}

void printing(void)
{
    char room[200];
    int count, written = 0;

    count = sprintf(room, "%d|%5d|%-5d|%05d|%+d|%i|%u", -1, 42, 42, 42, 42, INT_MIN, UINT_MAX);
    CHECK(said(room, "-1|   42|42   |00042|+42|-2147483648|4294967295") && count == (int)strlen(room));
    snprintf(room, sizeof room, "%hhd %hd %ld %lld %zu %jd %td", 257, 65537, LONG_MIN, 1LL, sizeof room, (intmax_t)-3, (ptrdiff_t)4);
    CHECK(said(room, "1 1 -9223372036854775808 1 200 -3 4"));
    snprintf(room, sizeof room, "%x %X %#x %o %#o %c %% %s %.2s %8s|%-8s|", 255, 255, 255, 8, 8, 'A', "Anna", "Bruno", "Eve", "Eve");
    CHECK(said(room, "ff FF 0xff 10 010 A % Anna Br      Eve|Eve     |"));
    snprintf(room, sizeof room, "%f %.2f %e %.3E %g %g %G", 1.5, 2.345, 12345.678, 0.00012, 0.0001, 1e-10, 1e20);
    CHECK(said(room, "1.500000 2.35 1.234568e+04 1.200E-04 0.0001 1e-10 1E+20"));
    snprintf(room, sizeof room, "%.14g %.17g %a %Lf %.0f %f %F", 0.1, 0.1, 1.0, 2.5L, 0.5, HUGE_VAL, -HUGE_VAL);
    CHECK(said(room, "0.1 0.10000000000000001 0x1p+0 2.500000 0 inf -INF"));
    snprintf(room, sizeof room, "%ls %.4ls|%4lc|", L"Zo\u00EB", L"Zo\u20AC", (__WINT_TYPE__)0xE9);
    CHECK(said(room, "Zo\u00EB Zo|  \u00E9|"));
    snprintf(room, sizeof room, "%*d %-*d %.*f%n", 4, 1, 4, 2, 1, 0.25, &written);
    CHECK(said(room, "   1 2    0.2") && written == 13);
    /* More of both kinds than there are registers. */
    count = message(room, sizeof room, "%d %g %d %g %d %g %d %g %d %g %d %g %d %g %d %g %d %g %s", 1, 1.5, 2, 2.5, 3, 3.5, 4, 4.5, 5,
                    5.5, 6, 6.5, 7, 7.5, 8, 8.5, 9, 9.5, "end");
    CHECK(said(room, "1 1.5 2 2.5 3 3.5 4 4.5 5 5.5 6 6.5 7 7.5 8 8.5 9 9.5 end") && count == (int)strlen(room));
    CHECK(message(room, 5, "%s", "Bruno and Eve") == 13 && said(room, "Brun"));
    CHECK(without_a_limit(room, "%s: %.1f", "Eve", 2.5) == 8 && said(room, "Eve: 2.5"));
    CHECK(sum(10, 1, 0.5, 2, 0.5, 3, 0.5, 4, 0.5, 5, 0.5) == 17.5);
    count = snprintf(room, sizeof room, "%p", (void *)room);
    CHECK(count > 2 && strncmp(room, "0x", 2) == 0);
}
