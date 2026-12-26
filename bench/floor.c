/*
 * The time that is left when none of Feiye's own code runs: PDFium alone reads, draws and lists the text
 * of the same pages, and memory alone is copied. Nothing built on PDFium can be quicker than this.
 *
 *   cc -O2 bench/floor.c -o floor -ldl -lpthread && ./floor libpdfium.so file.pdf [pages]
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define SCALE 1.75
#define MAX 16
typedef void *H;
typedef struct { int first, step; const char *lib; double read, draw, text; } Work;
static char *file;
static long size;
static int pages;
static unsigned sums[100000];

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

/* PDFium works on one thing at a time, so every thread loads a copy of its own. */
static void *work(void *arg) {
    Work *w = arg;
    char name[] = "/tmp/floor-XXXXXX";
    int fd = mkstemp(name);
    FILE *in = fopen(w->lib, "rb");
    char part[65536];
    for (size_t n; (n = fread(part, 1, sizeof part, in)) > 0;) if (write(fd, part, n) < 0) exit(1);
    fclose(in);
    close(fd);
    H l = dlopen(name, RTLD_NOW | RTLD_LOCAL);
    unlink(name);
    if (!l) { puts(dlerror()); exit(1); }
#define F(result, f, ...) result (*f)(__VA_ARGS__) = dlsym(l, #f)
    F(void, FPDF_InitLibrary, void);
    F(H, FPDF_LoadMemDocument64, const void *, size_t, const char *);
    F(int, FPDF_GetPageCount, H);
    F(H, FPDF_LoadPage, H, int);
    F(void, FPDF_ClosePage, H);
    F(double, FPDF_GetPageWidth, H);
    F(double, FPDF_GetPageHeight, H);
    F(H, FPDFBitmap_CreateEx, int, int, int, void *, int);
    F(void, FPDFBitmap_FillRect, H, int, int, int, int, unsigned long);
    F(void, FPDF_RenderPageBitmap, H, H, int, int, int, int, int, int);
    F(void, FPDFBitmap_Destroy, H);
    F(H, FPDFText_LoadPage, H);
    F(int, FPDFText_CountChars, H);
    F(unsigned, FPDFText_GetUnicode, H, int);
    F(int, FPDFText_GetLooseCharBox, H, int, void *);
    F(void, FPDFText_ClosePage, H);
    FPDF_InitLibrary();
    H d = FPDF_LoadMemDocument64(file, size, 0);
    if (!d) { puts("cannot read the file"); exit(1); }
    int count = FPDF_GetPageCount(d);
    if (count > pages) count = pages;
    unsigned *px = NULL;
    for (int i = w->first; i < count; i += w->step) {
        double t = now();
        H p = FPDF_LoadPage(d, i);
        w->read += now() - t;
        int wide = FPDF_GetPageWidth(p) * SCALE + .5, high = FPDF_GetPageHeight(p) * SCALE + .5;
        px = realloc(px, (size_t)wide * high * 4);
        t = now();
        H b = FPDFBitmap_CreateEx(wide, high, 4, px, wide * 4);
        FPDFBitmap_FillRect(b, 0, 0, wide, high, 0xFFFFFFFF);
        FPDF_RenderPageBitmap(b, p, 0, 0, wide, high, 0, 0x11);
        FPDFBitmap_Destroy(b);
        w->draw += now() - t;
        for (int k = 0; k < wide * high; k++) sums[i] = (sums[i] ^ px[k]) * 16777619u;
        t = now();
        H text = FPDFText_LoadPage(p);
        float box[4];
        for (int k = 0, n = FPDFText_CountChars(text); k < n; k++) FPDFText_GetUnicode(text, k), FPDFText_GetLooseCharBox(text, k, box);
        FPDFText_ClosePage(text);
        w->text += now() - t;
        FPDF_ClosePage(p);
    }
    if (w->first == 0) pages = count;
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 3) return puts("floor libpdfium.so file.pdf [pages]"), 1;
    FILE *f = fopen(argv[2], "rb");
    if (!f) return perror(argv[2]), 1;
    fseek(f, 0, SEEK_END);
    size = ftell(f);
    rewind(f);
    file = malloc(size);
    if (fread(file, 1, size, f) != (size_t)size) return 1;
    int most = argc > 3 ? atoi(argv[3]) : 40;
    if (most > 100000) most = 100000;
    int cores = sysconf(_SC_NPROCESSORS_ONLN);
    for (int n = 1; n <= cores && n <= MAX; n *= 2) {
        Work w[MAX] = {0};
        pthread_t t[MAX];
        pages = most;
        memset(sums, 0, sizeof sums);
        /* `pages` is only narrowed by the first thread, once it is done. */
        for (int i = 0; i < n; i++) w[i] = (Work){.first = i, .step = n, .lib = argv[1]};
        for (int i = 1; i < n; i++) pthread_create(t + i, NULL, work, w + i);
        work(w);
        for (int i = 1; i < n; i++) pthread_join(t[i], NULL);
        double read = 0, draw = 0, text = 0;
        for (int i = 0; i < n; i++) read += w[i].read, draw += w[i].draw, text += w[i].text;
        unsigned sum = 0;
        for (int i = 0; i < pages; i++) sum = sum * 31 + sums[i];
        printf("%2d at once, %d pages: per page read %.2f, draw %.2f, text %.2f ms; together %.2f ms a page; sum %08x\n", n, pages, read / pages, draw / pages,
               text / pages, (read + draw + text) / pages / n, sum);
    }
    size_t n = 1041 * 1474 * 4;
    volatile char *a = malloc(n), *b = malloc(n);
    double best = 1e9;
    memset((char *)a, 7, n);
    memset((char *)b, 1, n);
    for (int i = 0; i < 100; i++) {
        a[i] = i;
        double t = now();
        memcpy((char *)b, (const char *)a, n);
        if (b[i] != i) return 1;
        t = now() - t;
        if (t < best) best = t;
    }
    printf("copying one such picture in memory (%.1f MB): %.2f ms\n", n / 1e6, best);
}
