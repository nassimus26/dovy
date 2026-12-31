// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The web service of bench/web in C: H2O's event loop, and libpq in pipeline
// mode. The statements of the requests that wait share the connections, and
// leave together at the end of each turn of the loop.

#include <errno.h>
#include <libpq-fe.h>
#include <netinet/in.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#include <h2o.h>

enum { ROWS = 10000, CONNECTIONS = 8, MOST = 500 };

static const char READ[] = "select id, random_number from world where id = $1";
static const char WRITE[] = "update world set random_number = w.n from unnest($1::int[], $2::int[]) w(id, n) where world.id = w.id";

typedef struct {
    int id, number;
} World;

// A request that waits for its statements, in the order they were sent.
typedef struct Job {
    struct Job *next;
    h2o_req_t *req; // null once the client has gone
    struct Job **link; // what the request knows of the job
    int count, done;
    bool list, change, writing;
    char *error;
    World worlds[];
} Job;

typedef struct {
    PGconn *pg;
    h2o_socket_t *socket;
    Job *first, *last;
    bool dirty, writing;
} Connection;

static Connection connections[CONNECTIONS];
static h2o_globalconf_t config;
static h2o_context_t context;
static h2o_accept_ctx_t accept_context;

static int random_id(void) {
    static uint64_t state;
    if (state == 0) state = (uint64_t)time(NULL) * 0x9e3779b97f4a7c15u | 1;
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    return (int)((state >> 32) * ROWS >> 32) + 1;
}

static void send_text(h2o_req_t *req, int status, const char *reason, const char *type, size_t type_size, char *text, size_t size) {
    static h2o_generator_t generator = {NULL, NULL};
    req->res.status = status;
    req->res.reason = reason;
    req->res.content_length = size;
    h2o_add_header(&req->pool, &req->res.headers, H2O_TOKEN_CONTENT_TYPE, NULL, type, type_size);
    h2o_iovec_t body = h2o_iovec_init(text, size);
    h2o_start_response(req, &generator);
    h2o_send(req, &body, 1, H2O_SEND_STATE_FINAL);
}

static void send_json(h2o_req_t *req, char *text, size_t size) {
    send_text(req, 200, "OK", H2O_STRLIT("application/json"), text, size);
}

static char *put(char *at, const char *text, size_t size) {
    memcpy(at, text, size);
    return at + size;
}

static char *put_int(char *at, int n) {
    char digits[12];
    int i = 12;
    do digits[--i] = (char)('0' + n % 10);
    while ((n /= 10) != 0);
    return put(at, digits + i, (size_t)(12 - i));
}

static void answer(Job *job) {
    h2o_req_t *req = job->req;
    if (req == NULL) return;
    if (job->error) {
        size_t size = strlen(job->error);
        char *text = h2o_mem_alloc_pool(&req->pool, size);
        memcpy(text, job->error, size);
        send_text(req, 500, "Internal Server Error", H2O_STRLIT("text/plain"), text, size);
        return;
    }
    char *text = h2o_mem_alloc_pool(&req->pool, (size_t)job->count * 48 + 2), *at = text;
    if (job->list) *at++ = '[';
    for (int i = 0; i < job->count; i++) {
        if (i > 0) *at++ = ',';
        at = put(at, H2O_STRLIT("{\"id\":"));
        at = put_int(at, job->worlds[i].id);
        at = put(at, H2O_STRLIT(",\"randomNumber\":"));
        at = put_int(at, job->worlds[i].number);
        *at++ = '}';
    }
    if (job->list) *at++ = ']';
    send_json(req, text, (size_t)(at - text));
}

static void fail(const char *what, PGconn *pg) {
    fprintf(stderr, "%s: %s\n", what, pg ? PQerrorMessage(pg) : strerror(errno));
    exit(1);
}

static void enqueue(Connection *c, Job *job) {
    if (PQpipelineSync(c->pg) != 1) fail("pipeline", c->pg);
    job->next = NULL;
    if (c->first) c->last->next = job;
    else c->first = job;
    c->last = job;
    c->dirty = true;
}

static void send_reads(Connection *c, Job *job) {
    for (int i = 0; i < job->count; i++) {
        uint32_t id = htonl((uint32_t)job->worlds[i].id);
        const char *values[] = {(char *)&id};
        if (PQsendQueryPrepared(c->pg, "read", 1, values, (int[]){4}, (int[]){1}, 1) != 1) fail("read", c->pg);
    }
    enqueue(c, job);
}

// Gives each row a new number, and writes them in one statement.
static void send_write(Connection *c, Job *job) {
    enum { HEAD = 5 };
    uint32_t arrays[2][HEAD + 2 * MOST];
    int size = (HEAD + 2 * job->count) * 4;
    for (int a = 0; a < 2; a++) {
        uint32_t head[HEAD] = {htonl(1), 0, htonl(23), htonl((uint32_t)job->count), htonl(1)};
        memcpy(arrays[a], head, sizeof head);
    }
    for (int i = 0; i < job->count; i++) {
        job->worlds[i].number = random_id();
        arrays[0][HEAD + 2 * i] = arrays[1][HEAD + 2 * i] = htonl(4);
        arrays[0][HEAD + 2 * i + 1] = htonl((uint32_t)job->worlds[i].id);
        arrays[1][HEAD + 2 * i + 1] = htonl((uint32_t)job->worlds[i].number);
    }
    const char *values[] = {(char *)arrays[0], (char *)arrays[1]};
    if (PQsendQueryPrepared(c->pg, "write", 2, values, (int[]){size, size}, (int[]){1, 1}, 1) != 1) fail("write", c->pg);
    job->writing = true;
    enqueue(c, job);
}

static int integer(PGresult *r, int column) {
    uint32_t n;
    memcpy(&n, PQgetvalue(r, 0, column), 4);
    return (int)ntohl(n);
}

static void finish(Connection *c) {
    Job *job = c->first;
    c->first = job->next;
    if (job->change && !job->writing && !job->error) {
        send_write(c, job);
        return;
    }
    if (job->req) *job->link = NULL;
    answer(job);
    free(job->error);
    free(job);
}

static void on_read(h2o_socket_t *socket, const char *error) {
    Connection *c = socket->data;
    if (error || PQconsumeInput(c->pg) != 1) fail("the database", c->pg);
    while (c->first && !PQisBusy(c->pg)) {
        PGresult *r = PQgetResult(c->pg);
        if (!r) continue; // the end of one statement's answer
        Job *job = c->first;
        switch (PQresultStatus(r)) {
        case PGRES_TUPLES_OK:
            if (PQntuples(r) == 1) job->worlds[job->done++] = (World){integer(r, 0), integer(r, 1)};
            break;
        case PGRES_COMMAND_OK:
            break;
        case PGRES_PIPELINE_SYNC:
            finish(c);
            break;
        default:
            if (!job->error) job->error = strdup(PQresultErrorMessage(r));
        }
        PQclear(r);
    }
}

static void flush(Connection *c);

static void on_writable(h2o_socket_t *socket, const char *error) {
    Connection *c = socket->data;
    if (error) fail("the database", c->pg);
    c->writing = false;
    flush(c);
}

static void flush(Connection *c) {
    c->dirty = false;
    if (c->writing) return;
    int left = PQflush(c->pg);
    if (left < 0) fail("the database", c->pg);
    if (left) {
        c->writing = true;
        h2o_socket_notify_write(c->socket, on_writable);
    }
}

static void on_gone(void *link) {
    Job *job = *(Job **)link;
    if (job) job->req = NULL;
}

static int wanted(h2o_req_t *req) {
    if (req->query_at == SIZE_MAX) return 1;
    h2o_iovec_t query = h2o_iovec_init(req->path.base + req->query_at + 1, req->path.len - req->query_at - 1);
    if (query.len < 3 || memcmp(query.base, "n=", 2) != 0) return 1;
    long n = 0;
    for (size_t i = 2; i < query.len && query.base[i] >= '0' && query.base[i] <= '9' && n <= MOST; i++) n = n * 10 + query.base[i] - '0';
    return n < 1 ? 1 : n > MOST ? MOST : (int)n;
}

static int by_id(const void *a, const void *b) { return ((const World *)a)->id - ((const World *)b)->id; }

static int start(h2o_req_t *req, int count, bool list, bool change) {
    static int next;
    Job *job = calloc(1, sizeof *job + (size_t)count * sizeof(World));
    *job = (Job){.req = req, .count = count, .list = list, .change = change};
    for (int i = 0; i < count; i++) {
        int id, seen;
        do {
            id = random_id();
            seen = 0;
            for (int j = 0; change && j < i; j++) seen |= job->worlds[j].id == id;
        } while (seen);
        job->worlds[i].id = id;
    }
    if (change) qsort(job->worlds, (size_t)count, sizeof(World), by_id);
    job->link = h2o_mem_alloc_shared(&req->pool, sizeof job, on_gone);
    *job->link = job;
    send_reads(&connections[next++ % CONNECTIONS], job);
    return 0;
}

static int on_json(h2o_handler_t *self, h2o_req_t *req) {
    (void)self;
    char *text = h2o_mem_alloc_pool(&req->pool, 64);
    int size = snprintf(text, 64, "{\"message\":\"%s\"}", "Hello, World!");
    send_json(req, text, (size_t)size);
    return 0;
}

static int on_db(h2o_handler_t *self, h2o_req_t *req) {
    (void)self;
    return start(req, 1, false, false);
}

static int on_queries(h2o_handler_t *self, h2o_req_t *req) {
    (void)self;
    return start(req, wanted(req), true, false);
}

static int on_updates(h2o_handler_t *self, h2o_req_t *req) {
    (void)self;
    return start(req, wanted(req), true, true);
}

static void on_accept(h2o_socket_t *listener, const char *error) {
    if (error) return;
    for (h2o_socket_t *s; (s = h2o_evloop_socket_accept(listener)) != NULL;) h2o_accept(&accept_context, s);
}

static void connect_all(h2o_loop_t *loop) {
    char text[96];
    snprintf(text, sizeof text, "host=127.0.0.1 port=%s user=bench dbname=bench sslmode=disable", getenv("DB_PORT"));
    for (Connection *c = connections; c < connections + CONNECTIONS; c++) {
        c->pg = PQconnectdb(text);
        if (PQstatus(c->pg) != CONNECTION_OK) fail("connect", c->pg);
        PQclear(PQprepare(c->pg, "read", READ, 0, NULL));
        PQclear(PQprepare(c->pg, "write", WRITE, 0, NULL));
        if (PQsetnonblocking(c->pg, 1) != 0 || PQenterPipelineMode(c->pg) != 1) fail("pipeline", c->pg);
        c->socket = h2o_evloop_socket_create(loop, PQsocket(c->pg), H2O_SOCKET_FLAG_DONT_READ);
        c->socket->data = c;
        h2o_socket_read_start(c->socket, on_read);
    }
}

static void route(h2o_hostconf_t *host, const char *path, int (*on)(h2o_handler_t *, h2o_req_t *)) {
    h2o_create_handler(h2o_config_register_path(host, path, 0), sizeof(h2o_handler_t))->on_req = on;
}

int main(void) {
    const char *port = getenv("PORT");
    h2o_config_init(&config);
    h2o_hostconf_t *host = h2o_config_register_host(&config, h2o_iovec_init(H2O_STRLIT("default")), 65535);
    route(host, "/json", on_json);
    route(host, "/db", on_db);
    route(host, "/queries", on_queries);
    route(host, "/updates", on_updates);
    h2o_loop_t *loop = h2o_evloop_create();
    h2o_context_init(&context, loop, &config);
    accept_context = (h2o_accept_ctx_t){.ctx = &context, .hosts = config.hosts};
    connect_all(loop);

    int fd = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0), on = 1;
    struct sockaddr_in address = {.sin_family = AF_INET, .sin_port = htons((uint16_t)atoi(port ? port : "8080")), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on);
    if (bind(fd, (struct sockaddr *)&address, sizeof address) != 0 || listen(fd, 1024) != 0) fail("listen", NULL);
    h2o_socket_read_start(h2o_evloop_socket_create(loop, fd, H2O_SOCKET_FLAG_DONT_READ), on_accept);
    while (h2o_evloop_run(loop, INT32_MAX) == 0) {
        for (Connection *c = connections; c < connections + CONNECTIONS; c++) {
            if (c->dirty) flush(c);
        }
    }
    return 1;
}
