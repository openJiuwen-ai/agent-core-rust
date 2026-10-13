// Load smoke test (ArkTS) — verifies the cross-compiled `libjiuwenrust_napi.so`
// loads and a real registered method is callable from ArkTS.
//
// (Was the M1 `add(2,3)` toolchain spike; `add` was deleted in B01 — the
// interface-normalization batch — because a bare unprefixed name violates
// 《openjiuwen-napi 接口规范》§2-2. The probe now calls `runnerIsStarted()`,
// which is side-effect-free and returns a plain number.)
//
// Steps in DevEco:
//   1. `cargo build --target aarch64-unknown-linux-ohos -p openjiuwen-napi`
//   2. copy target/aarch64-unknown-linux-ohos/release/libjiuwenrust_napi.so
//      into the DevEco module's `libs/arm64-v8a/`
//   3. add `oh-package.json5` + `Index.ets` + this file to the module
//   4. import from the test page: `import { runSmoke } from './ohos_load_test'`
//   5. call `runSmoke()` from onAppear; check hilog for the success line.

import jiuwen from 'libjiuwenrust_napi.so';

export function runSmoke(): void {
  // `runnerIsStarted()` returns 0/1 (the Runner is not started at import time).
  // Any number back means the .so loaded and the method table resolved.
  const started: number = jiuwen.runnerIsStarted();
  console.info(`[openjiuwen-napi] runnerIsStarted()=${started}`); // => 0
}
