/* A header for run/c_inline.dovy: inline functions and tagged typedefs
   (chapter 15.2), as macOS's <ctype.h> and <stdio.h> write them. */

typedef struct __sPoint { int x; int y; } Point;

static inline int twice(int n) { return n * 2; }

inline int clampTo(int v, int lo, int hi) { return v < lo ? lo : v > hi ? hi : v; }

static inline void bump(Point *p) { p->x += 1; }

static inline int pointSum(const Point *p) { return p->x + p->y; }
