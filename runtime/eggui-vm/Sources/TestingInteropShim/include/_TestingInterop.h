#ifndef EGGUI_TESTING_INTEROP_H
#define EGGUI_TESTING_INTEROP_H

#include <stddef.h>

/// Minimal fallback-event-handler bridge for Swift Testing.
///
/// Swift Testing's `Testing` library autolinks `lib_TestingInterop`, which the
/// Xcode toolchain provides but Command Line Tools does not. The package never
/// installs a fallback handler under `swift test`, so the no-op implementations
/// are sufficient for this project's test target.
void *_Nullable _swift_testing_getFallbackEventHandler(void);
void _swift_testing_installFallbackEventHandler(void *_Nullable handler);

#endif
