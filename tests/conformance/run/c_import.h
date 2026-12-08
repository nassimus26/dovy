/* A header for run/c_import.dovy: what `import c` binds (chapter 15.2). */
#include <stddef.h>

#define GREETING "hi from C"
#define ANSWER 42
#define MASK 0xF0u
#define RATIO 2.5
#define NEGATIVE (-3)
#define NOT_A_CONSTANT(x) ((x) + 1)

enum shade { SHADE_LIGHT, SHADE_DARK = 10, SHADE_DARKER };

typedef struct counter counter_t;

/* Functions of the C library, declared again here. */
size_t strlen(const char *s);
int abs(int n);
void *calloc(size_t count, size_t size);
void free(void *p);

/* A function that takes a callback, and a variadic one. */
void with_callback(void (*f)(int));
int sum_all(int count, ...);
