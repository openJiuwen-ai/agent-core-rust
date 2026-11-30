// openjiuwen-napi load-probe page.
//
// Imports the cross-compiled Rust cdylib as an ArkTS native module and calls a
// real registered method. If the toolchain is correct end-to-end, the page
// shows the probe result (proving: Rust .so built for
// aarch64-unknown-linux-ohos → libace_napi.z.so NAPI runtime → ArkTS import →
// call).
//
// (Was the M1 `add(a, b)` spike page; `add` was deleted in B01 — the
// interface-normalization batch — since a bare unprefixed name violates
// 《openjiuwen-napi 接口规范》§2-2. The probe now calls `runnerIsStarted()`,
// which is side-effect-free and returns a plain number. The real end-to-end
// demo lives in `Chat.ets`.)
//
// Import style mirrors the qwen-audio-harmonyos reference project (a known-good
// OHOS NAPI app): `import * as ns from 'lib<name>.so'` + a `cpp/types/lib<name>/`
// `.d.ts` with `export function` declarations. DevEco auto-discovers the
// `.d.ts` at that path — no `file:` dependency in oh-package.json5 needed.

import { hilog } from '@kit.PerformanceAnalysisKit';
import * as jiuwen from 'openjiuwen';

const DOMAIN = 0x0000;
const TAG = 'JiuwenNapiProbe';

@Entry
@Component
struct Index {
  @State result: string = '(not computed yet)';
  @State ok: boolean = false;

  aboutToAppear(): void {
    try {
      // The e2e assertion: the native module resolved and a real method ran.
      // `runnerIsStarted()` returns 0 (not started) until `runnerStart()`.
      const started: number = jiuwen.runnerIsStarted();
      this.ok = true;
      this.result = `runnerIsStarted() = ${started}`;
      hilog.info(DOMAIN, TAG, '%{public}s', this.result);
    } catch (e) {
      const msg = e instanceof Error ? `${e.name}: ${e.message}` : String(e);
      this.ok = false;
      this.result = `ERR ${msg}`;
      hilog.error(DOMAIN, TAG, 'aboutToAppear threw: %{public}s', msg);
    }
  }

  build() {
    RelativeContainer() {
      Column() {
        Text('openjiuwen-napi')
          .fontSize(28)
          .fontWeight(FontWeight.Bold)
          .margin({ bottom: 24 })
        Text(this.result)
          .fontSize(40)
          .fontColor(this.ok ? Color.Green : Color.Red)
      }
      .justifyContent(FlexAlign.Center)
    }
    .height('100%')
    .width('100%')
  }
}
