// M1 toolchain-spike smoke test (ArkTS).
//
// Drop this into a DevEco test module (or an entry page) to verify the
// cross-compiled `libjiuwenrust_napi.so` loads and `add` is callable from
// ArkTS. The real e2e assertion is simply: this runs on-device/emulator and
// prints `add(2,3)=5`.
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
  const sum: number = jiuwen.add(2, 3);
  // Expect 5. hilog tag matches the module name for grepping.
  console.info(`[openjiuwen-napi] add(2,3)=${sum}`); // => add(2,3)=5
}
