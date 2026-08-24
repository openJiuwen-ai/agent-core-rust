// HarmonyOS / ArkTS entry for the openjiuwen-napi native module.
//
// Usage (from an ArkTS page/ability):
//   import jiuwen from 'libjiuwenrust_napi.so'
//   const sum: number = jiuwen.add(2, 3)   // => 5
//
// (M1) Only `add` is exposed — this proves the NAPI cross-compile toolchain
// end-to-end (Rust .so -> libace_napi.z.so -> ArkTS import -> call). M2+
// adds createReActAgent / configure / invoke / stream / addCallbackTool
// mirroring the jni bridge's JniReActAgent surface.

// Re-export the native module so consumers import from this package by name.
export default globalThis.requireNapi('jiuwenrust_napi', true) as NapiModule;

interface NapiModule {
  add(a: number, b: number): number;
}
