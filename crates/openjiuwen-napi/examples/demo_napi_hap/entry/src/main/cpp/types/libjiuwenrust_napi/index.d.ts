// Type declaration for the openjiuwen-napi M1 native module
// (libjiuwenrust_napi.so). Mirrors the OHOS C++ NAPI template's and the
// qwen-audio reference's `cpp/types/lib<name>/index.d.ts` convention: named
// `export function` exports + an oh-package.json5 declaring
// `"name": "lib<name>.so"` + `"types"`.
//
// ArkTS imports this module with a NAMESPACE import, matching the qwen-audio
// reference (`import * as ns from 'libX.so'`):
//   import * as jiuwen from 'libjiuwenrust_napi.so';
//   jiuwen.add(2, 3)

export function add(a: number, b: number): number;
