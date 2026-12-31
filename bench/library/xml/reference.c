// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// `parse` of main.dovy with libxml2: the document's tree, freed after each
// turn. It looks at more than Dovy's reader: namespaces, DTDs, encodings.
#include <libxml/parser.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static long x = 42;
static long next(long n) { x = (x * 1103515245 + 12345) % 2147483648; return x / 65536 % n; }
static long now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000000L + t.tv_nsec; }

static long check(xmlNode *e) {
    long n = 1 + strlen((char *)e->name), text = 0;
    int children = 0;
    for (xmlAttr *a = e->properties; a; a = a->next) {
        n += strlen((char *)a->name);
        for (xmlNode *t = a->children; t; t = t->next) n += strlen((char *)t->content);
    }
    for (xmlNode *c = e->children; c; c = c->next) {
        if (c->type == XML_ELEMENT_NODE) { children++; n += check(c); }
        else if (c->type == XML_TEXT_NODE || c->type == XML_CDATA_SECTION_NODE) text += strlen((char *)c->content);
    }
    return children ? n : n + text;
}

int main(void) {
    static const char *names[] = {"Alice Martin", "Bruno Costa", "Chloé Dupont", "David Stone"};
    static const char *cities[] = {"Paris", "Lyon", "Berlin", "Oslo"};
    static const int sizes[] = {10, 2000};
    for (int s = 0; s < 2; s++) {
        int orders = sizes[s];
        char *t = malloc(1000 + 900 * (size_t)orders);
        size_t n = sprintf(t, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- The orders of the day -->\n<Orders day=\"today\">\n  <orders>\n");
        x = 42;
        for (long i = 1; i <= orders; i++) {
            n += sprintf(t + n, "    <item id=\"%ld\">\n", i * 1000 + next(1000));
            n += sprintf(t + n, "      <customer vip=\"%s\">\n", next(2) == 1 ? "true" : "false");
            n += sprintf(t + n, "        <name>%s</name>\n", names[next(4)]);
            n += sprintf(t + n, "        <city>%s</city>\n      </customer>\n", cities[next(4)]);
            if (next(4) == 0) n += sprintf(t + n, "      <note><![CDATA[Leave at door %ld: ring & wait]]></note>\n", next(100));
            else n += sprintf(t + n, "      <note>Leave at door %ld: ring &amp; wait &lt;twice&gt;</note>\n", next(100));
            n += sprintf(t + n, "      <lines>\n");
            for (long k = next(3); k >= 0; k--) {
                long sku = next(9000) + 1000, count = next(20) + 1, whole = next(300), part = next(9) + 1;
                n += sprintf(t + n, "        <item><sku>A%ld</sku><count>%ld</count><price>%ld.%ld</price></item>\n", sku, count, whole, part);
            }
            n += sprintf(t + n, "      </lines>\n    </item>\n");
        }
        n += sprintf(t + n, "  </orders>\n</Orders>\n");
        int turns = 5000 / orders < 3 ? 3 : 5000 / orders;
        fprintf(stderr, "size %d %zu\n", orders, n);
        long sum = 0, start = 0;
        for (int k = -1; k < turns; k++) {
            if (k == 0) start = now();
            xmlDoc *d = xmlReadMemory(t, n, NULL, NULL, 0);
            if (!d) return 1;
            if (k == turns - 1) sum = check(xmlDocGetRootElement(d));
            xmlFreeDoc(d);
        }
        printf("parse %d %.1f %ld\n", orders, (double)(now() - start) / turns, sum);
        free(t);
    }
}
