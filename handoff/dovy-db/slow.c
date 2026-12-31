#define _GNU_SOURCE
#include <dlfcn.h>
#include <unistd.h>
#include <stdlib.h>
static int n; int fdatasync(int fd){static int(*r)(int);if(!r)r=dlsym(RTLD_NEXT,"fdatasync");int k=__sync_add_and_fetch(&n,1);int us=atoi(getenv("SLOW_US"));int ev=atoi(getenv("SLOW_EVERY"));if(k%ev==0)usleep(us);return r(fd);}
