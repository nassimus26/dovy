// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tls in C: the same connections with OpenSSL, TLS 1.3 only, the server
// on a thread of its own and the client checking the chain and the host
// name, one message each way, without Nagle's delay, as Dovy's sockets.

#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <openssl/err.h>
#include <openssl/ssl.h>
#include <openssl/x509v3.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static const char *CA = "308201643082010aa00302010202144e56b323d5edd56de0cec785a066d867f7a0df3d300a06082a8648ce3d04030230173115301306035504030c0c446f767920546573742043413020170d3236313230393138333235365a180f32313236313131353138333235365a30173115301306035504030c0c446f767920546573742043413059301306072a8648ce3d020106082a8648ce3d03010703420004113458ab8865e1d063e75d4ad63a6b7660bd5aacb8f2073eedd0c66589b1752ade409b8f5d0dba91a6963bfd4ed01d123dbb262f25cad6d7055c18ce54c23043a3323030301d0603551d0e0416041451afc21db204322607f9320b3fa59bfb4e597486300f0603551d130101ff040530030101ff300a06082a8648ce3d0403020348003045022100ee0eff8108b8e87e661cdd77e8055482da7f855f76bb2e67ab626f0cc3ca99890220248fd9b1d17763153791515fa1f4d46eade13f615ae6620d4718b832f9833710";
static const char *LEAF = "308201653082010ba0030201020214547451ef44cc9faa338bcfd7d7e42c24aa547c91300a06082a8648ce3d04030230173115301306035504030c0c446f767920546573742043413020170d3236313230393138333235365a180f32313236313131353138333235365a30143112301006035504030c096c6f63616c686f73743059301306072a8648ce3d020106082a8648ce3d030107034200044cc9c3b5f74c22fa01d429240199522dcfd4a04fc00c46d42bdec058ffe3b106870369166f23b11ece75836c2e1a8406ed100395e626a49767c0ea5130209321a336303430090603551d130402300030270603551d110420301e82096c6f63616c686f7374820b2a2e646f76792e7465737487047f000001300a06082a8648ce3d04030203480030450221008f133f73925d2caf94730249107e99878269392c3c40b235218e8dc005df5103022020f9608b8525f4b553c07a434ebac8fbc0fa0b9d4418d11d24095dc9c715eef5";
static const char *LEAF_KEY = "308187020100301306072a8648ce3d020106082a8648ce3d030107046d306b020101042081533b2526444487bb208372178aa458b9984c47fe576041cb23970f5d4f645ea144034200044cc9c3b5f74c22fa01d429240199522dcfd4a04fc00c46d42bdec058ffe3b106870369166f23b11ece75836c2e1a8406ed100395e626a49767c0ea5130209321";

static unsigned char *unhex(const char *h, long *len) {
    size_t n = strlen(h) / 2;
    unsigned char *out = malloc(n);
    for (size_t i = 0; i < n; i++) sscanf(h + 2 * i, "%2hhx", &out[i]);
    *len = (long)n;
    return out;
}

static X509 *cert(const char *h) {
    long n;
    unsigned char *der = unhex(h, &n);
    const unsigned char *p = der;
    X509 *x = d2i_X509(NULL, &p, n);
    free(der);
    return x;
}

static long long size;
static int listener;
static SSL_CTX *server_ctx;
static long long served;

static void *serve(void *arg) {
    (void)arg;
    for (long long i = 0; i < size; i++) {
        int fd = accept(listener, NULL, NULL);
        int one = 1;
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
        SSL *s = SSL_new(server_ctx);
        SSL_set_fd(s, fd);
        if (SSL_accept(s) != 1) { ERR_print_errors_fp(stderr); exit(1); }
        char buf[64];
        int n = SSL_read(s, buf, sizeof buf);
        SSL_write(s, buf, n);
        served += n;
        SSL_shutdown(s);
        SSL_free(s);
        close(fd);
    }
    return NULL;
}

int main(int argc, char **argv) {
    size = argc > 1 ? atoll(argv[1]) : 10;
    X509 *ca = cert(CA), *leaf = cert(LEAF);
    long kn;
    unsigned char *kder = unhex(LEAF_KEY, &kn);
    const unsigned char *kp = kder;
    EVP_PKEY *key = d2i_AutoPrivateKey(NULL, &kp, kn);

    server_ctx = SSL_CTX_new(TLS_server_method());
    SSL_CTX_set_min_proto_version(server_ctx, TLS1_3_VERSION);
    SSL_CTX_set_num_tickets(server_ctx, 0);
    SSL_CTX_use_certificate(server_ctx, leaf);
    X509_up_ref(ca);
    SSL_CTX_add_extra_chain_cert(server_ctx, ca);
    SSL_CTX_use_PrivateKey(server_ctx, key);

    SSL_CTX *client_ctx = SSL_CTX_new(TLS_client_method());
    SSL_CTX_set_min_proto_version(client_ctx, TLS1_3_VERSION);
    SSL_CTX_set_session_cache_mode(client_ctx, SSL_SESS_CACHE_OFF);
    X509_STORE_add_cert(SSL_CTX_get_cert_store(client_ctx), ca);
    SSL_CTX_set_verify(client_ctx, SSL_VERIFY_PEER, NULL);
    SSL_CTX_set1_groups_list(client_ctx, "X25519");

    struct sockaddr_in addr = {0};
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    listener = socket(AF_INET, SOCK_STREAM, 0);
    bind(listener, (struct sockaddr *)&addr, sizeof addr);
    listen(listener, 64);
    socklen_t alen = sizeof addr;
    getsockname(listener, (struct sockaddr *)&addr, &alen);

    pthread_t t;
    pthread_create(&t, NULL, serve, NULL);
    long long bytes = 0;
    for (long long i = 0; i < size; i++) {
        int fd = socket(AF_INET, SOCK_STREAM, 0);
        int one = 1;
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
        connect(fd, (struct sockaddr *)&addr, sizeof addr);
        SSL *s = SSL_new(client_ctx);
        SSL_set_fd(s, fd);
        SSL_set_tlsext_host_name(s, "localhost");
        SSL_set1_host(s, "localhost");
        if (SSL_connect(s) != 1) { ERR_print_errors_fp(stderr); return 1; }
        char msg[64], buf[64];
        int n = snprintf(msg, sizeof msg, "ping %lld", i);
        SSL_write(s, msg, n);
        int got;
        while ((got = SSL_read(s, buf, sizeof buf)) > 0) bytes += got;
        SSL_shutdown(s);
        SSL_free(s);
        close(fd);
    }
    pthread_join(t, NULL);
    printf("%lld %lld\n", size, bytes + served);
    return 0;
}
