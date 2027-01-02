/* Structs of every size that the calling rules of 64-bit Windows treat differently. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define API __declspec(dllexport)

typedef struct { uint8_t a; } One;
typedef struct { int16_t a, b; } Four;
typedef struct { float x, y; } Eight;
typedef struct { int8_t a; int32_t b; double c; } Mixed;
typedef struct { int32_t a, b, c; } Twelve;

API One one(One v) { v.a += 1; return v; }
API Four four(Four v) { Four r = { v.b, v.a }; return r; }
API Eight eight(Eight v, float by) { v.x *= by; v.y *= by; return v; }
API Mixed mixed(Mixed v) { v.a = -v.a; v.b *= 2; v.c /= 2; return v; }
API Twelve twelve(int32_t start) { Twelve r = { start, start + 1, start + 2 }; return r; }
API void fill(Mixed *out, int32_t n) { out->a = (int8_t)n; out->b = n * 10; out->c = n + 0.5; }
API bool flip(bool v) { return !v; }
API int8_t small(int8_t a, uint16_t b) { return (int8_t)(a + b); }
API double many(int32_t a, double b, float c, int64_t d, uint8_t e, double f) { return a + b + c + d + e + f; }
API const char *maybe(int32_t n) { return n > 0 ? "found" : 0; }

typedef Mixed (*Change)(Mixed, Four, void *);
API Mixed call(Change change, void *data) {
    Mixed m = { 1, 2, 3.0 };
    Four f = { 4, 5 };
    return change(m, f, data);
}
typedef struct { Change change; int32_t count; } Table;
API double call_table(Table *table, void *data) {
    double sum = 0;
    for (int32_t i = 0; i < table->count; i++) sum += call(table->change, data).c;
    return sum;
}

/* Without gaps: one fits into a register, the other doesn't. */
#pragma pack(push, 1)
typedef struct { uint8_t a; uint32_t b; uint16_t c; uint8_t d; } Tight;
typedef struct { uint8_t a; double b; Mixed c; } Long;
#pragma pack(pop)

API Tight tight(Tight v) { Tight r = { v.d, v.b + 1, v.a, (uint8_t)v.c }; return r; }
API Long longer(Long v) { v.a += 1; v.b *= 2; v.c.b += 7; return v; }
API void change(Long *v) { v->c.c = 9.5; v->a = 200; }
API int32_t sizes(int32_t which) { return which == 0 ? sizeof(Tight) : which == 1 ? sizeof(Long) : sizeof(Mixed); }
API uint64_t place(void) { return offsetof(Long, c.c); }
