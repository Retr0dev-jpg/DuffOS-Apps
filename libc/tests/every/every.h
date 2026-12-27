/* What the parts of the test program have in common. */

#ifndef EVERY_H
#define EVERY_H

/* Looks whether something is so, and says where if it is not. */
#define CHECK(what) check((what) != 0, __FILE__, __LINE__, #what)

void check(int is_so, const char *file, int line, const char *what);

/* The parts. */
void texts(void);
void characters(void);
void memory(void);
void sorting(void);
void whole_numbers(void);
void floating_point(void);
void printing(void);
void files(void);
void jumping(void);
void signals(void);
void dates(void);
void surroundings(const char *program);

#endif
