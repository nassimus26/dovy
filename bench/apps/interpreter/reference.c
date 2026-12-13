// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// interpreter in C, written as main.dovy is, as C programs have it: one
// struct with a tag for the tree's nodes, a switch to run them, and an
// array of slots for the variables.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct Node Node;
struct Node {
    char op;      // n number, v variable, = assign, i if, w while, else the operator
    long long value;   // the number or the slot
    Node *left, *right;
    Node **yes, **otherwise;
    int yes_count, otherwise_count;
};

static long long eval(const Node *e, const long long *env) {
    if (e->op == 'n') return e->value;
    if (e->op == 'v') return env[e->value];
    long long a = eval(e->left, env), b = eval(e->right, env);
    switch (e->op) {
    case '+': return a + b;
    case '*': return a * b;
    case '/': return a / b;
    case '%': return a % b;
    case '<': return a < b;
    default: return a == b;
    }
}

static void run(Node **stmts, int count, long long *env) {
    for (int i = 0; i < count; i++) {
        Node *s = stmts[i];
        if (s->op == '=') {
            env[s->value] = eval(s->left, env);
        } else if (s->op == 'i') {
            if (eval(s->left, env) != 0) run(s->yes, s->yes_count, env);
            else run(s->otherwise, s->otherwise_count, env);
        } else {
            while (eval(s->left, env) != 0) run(s->yes, s->yes_count, env);
        }
    }
}

// A token: a number (kind 0), a name (1), a symbol (2) or the end (3).
typedef struct {
    int kind;
    char text[8];
    long long value;
} Token;

static Token *tokens;
static int token_count, at;
static char names[64][8];
static int name_count;

static int digit(char c) { return c >= '0' && c <= '9'; }
static int letter(char c) { return c >= 'a' && c <= 'z'; }

static void read_tokens(const char *s) {
    int room = 64;
    tokens = malloc(room * sizeof(Token));
    size_t i = 0, n = strlen(s);
    for (;;) {
        if (token_count == room) tokens = realloc(tokens, (room *= 2) * sizeof(Token));
        Token *t = &tokens[token_count];
        memset(t, 0, sizeof *t);
        if (i >= n) {
            t->kind = 3;
            token_count++;
            return;
        }
        char c = s[i];
        if (c == ' ' || c == '\n') {
            i++;
            continue;
        }
        if (digit(c)) {
            while (i < n && digit(s[i])) t->value = t->value * 10 + (s[i++] - '0');
        } else if (letter(c)) {
            size_t start = i;
            while (i < n && (letter(s[i]) || digit(s[i]))) i++;
            t->kind = 1;
            memcpy(t->text, s + start, i - start);
        } else if (c == '=' && i + 1 < n && s[i + 1] == '=') {
            t->kind = 2;
            strcpy(t->text, "==");
            i += 2;
        } else {
            t->kind = 2;
            t->text[0] = c;
            i++;
        }
        token_count++;
    }
}

static long long slot(const char *name) {
    for (int i = 0; i < name_count; i++) {
        if (strcmp(names[i], name) == 0) return i;
    }
    strcpy(names[name_count], name);
    return name_count++;
}

static int symbol(const char *text) { return tokens[at].kind == 2 && strcmp(tokens[at].text, text) == 0; }

static void skip(const char *text) {
    if (!symbol(text)) {
        fprintf(stderr, "expected %s\n", text);
        exit(1);
    }
    at++;
}

static Node *node(char op, long long value, Node *left, Node *right) {
    Node *n = calloc(1, sizeof(Node));
    n->op = op;
    n->value = value;
    n->left = left;
    n->right = right;
    return n;
}

static Node *comparison(void);

static Node *primary(void) {
    Token *t = &tokens[at++];
    if (t->kind == 0) return node('n', t->value, NULL, NULL);
    if (t->kind == 1) return node('v', slot(t->text), NULL, NULL);
    Node *inner = comparison();
    skip(")");
    return inner;
}

static Node *product(void) {
    Node *left = primary();
    while (symbol("*") || symbol("/") || symbol("%")) {
        char op = tokens[at++].text[0];
        left = node(op, 0, left, primary());
    }
    return left;
}

static Node *sum(void) {
    Node *left = product();
    while (symbol("+")) {
        at++;
        left = node('+', 0, left, product());
    }
    return left;
}

static Node *comparison(void) {
    Node *left = sum();
    if (symbol("<")) {
        at++;
        return node('<', 0, left, sum());
    }
    if (symbol("==")) {
        at++;
        return node('=', 0, left, sum());
    }
    return left;
}

static Node *statement(void);

static Node **block(int *count) {
    skip("{");
    int room = 4;
    Node **out = malloc(room * sizeof(Node *));
    *count = 0;
    while (!symbol("}")) {
        if (*count == room) out = realloc(out, (room *= 2) * sizeof(Node *));
        out[(*count)++] = statement();
    }
    skip("}");
    return out;
}

static Node *statement(void) {
    Token *t = &tokens[at++];
    if (strcmp(t->text, "while") == 0) {
        Node *s = node('w', 0, comparison(), NULL);
        s->yes = block(&s->yes_count);
        return s;
    }
    if (strcmp(t->text, "if") == 0) {
        Node *s = node('i', 0, comparison(), NULL);
        s->yes = block(&s->yes_count);
        if (tokens[at].kind == 1 && strcmp(tokens[at].text, "else") == 0) {
            at++;
            s->otherwise = block(&s->otherwise_count);
        }
        return s;
    }
    long long target = slot(t->text);
    skip("=");
    Node *value = comparison();
    skip(";");
    return node('=', target, value, NULL);
}

static char *source(long long size) {
    char *text = malloc(120 * 160 + 1024);
    char *p = text;
    for (int v = 0; v < 16; v++) p += sprintf(p, "v%d = %d;\n", v, v + 1);
    p += sprintf(p, "n = 0;\nwhile n < %lld {\n", size);
    long long x = 1;
    for (int i = 0; i < 120; i++) {
        x = x * 48271 % 2147483647;
        long long a = x % 16, b = x / 16 % 16, c = x / 256 % 16, k = x / 4096 % 97 + 2;
        switch (x / 1048576 % 4) {
        case 0:
            p += sprintf(p, "v%lld = (v%lld * %lld + v%lld) %% 9973;\n", a, b, k, c);
            break;
        case 1:
            p += sprintf(p, "if v%lld %s v%lld { v%lld = (v%lld + %lld) %% 9973; } else { v%lld = (v%lld * 3 + v%lld) %% 9973; }\n",
                         b, k % 2 == 0 ? "<" : "==", c, a, a, k, a, a, b);
            break;
        case 2:
            p += sprintf(p, "v%lld = (v%lld + v%lld * v%lld + %lld) %% 9973;\n", a, b, c, c, k);
            break;
        default:
            p += sprintf(p, "t = 0; while t < %lld { t = t + 1; v%lld = (v%lld + v%lld / (t + 1) + t) %% 9973; }\n", k % 5 + 1, a, a, b);
        }
    }
    strcpy(p, "n = n + 1;\n}\n");
    return text;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    read_tokens(source(size));
    int room = 64, count = 0;
    Node **program = malloc(room * sizeof(Node *));
    while (tokens[at].kind != 3) {
        if (count == room) program = realloc(program, (room *= 2) * sizeof(Node *));
        program[count++] = statement();
    }
    long long *env = calloc(name_count, sizeof(long long));
    run(program, count, env);
    long long total = 0;
    for (int v = 0; v < 16; v++) {
        char name[8];
        sprintf(name, "v%d", v);
        total = (total * 31 + env[slot(name)]) % 1000000007;
    }
    printf("%d %lld\n", token_count, total);
    return 0;
}
