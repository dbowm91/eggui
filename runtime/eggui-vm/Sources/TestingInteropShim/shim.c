#include "_TestingInterop.h"

void *_Nullable _swift_testing_getFallbackEventHandler(void) {
    return NULL;
}

void _swift_testing_installFallbackEventHandler(void *_Nullable handler) {
    (void)handler;
}
