// openjiuwen-napi M1 toolchain-spike page.
//
// Imports the cross-compiled Rust cdylib as an ArkTS native module and calls
// `add(a, b)`. If the toolchain is correct end-to-end, the page shows
// "add(2, 3) = 5" (proving: Rust .so built for aarch64-unknown-linux-ohos →
// libace_napi.z.so NAPI runtime → ArkTS import → call).
//
// Import style mirrors the qwen-audio-harmonyos reference project (a known-good
// OHOS NAPI app): `import * as ns from 'lib<name>.so'` + a `cpp/types/lib<name>/`
// `.d.ts` with `export function` declarations. DevEco auto-discovers the
// `.d.ts` at that path — no `file:` dependency in oh-package.json5 needed.

import { hilog } from '@kit.PerformanceAnalysisKit';
import * as jiuwen from 'libjiuwenrust_napi.so';

const DOMAIN = 0x0000;
const TAG = 'JiuwenNapiAdd';

@Entry
@Component
struct Index {
  @State result: string = '(not computed yet)';

  aboutToAppear(): void {
    try {
      // The actual e2e assertion: add(2, 3) must return 5.
      const sum: number = jiuwen.add(2, 3);
      this.result = `add(2, 3) = ${sum}`;
      hilog.info(DOMAIN, TAG, '%{public}s', this.result);
    } catch (e) {
      const msg = e instanceof Error ? `${e.name}: ${e.message}` : String(e);
      this.result = `ERR ${msg}`;
      hilog.error(DOMAIN, TAG, 'aboutToAppear threw: %{public}s', msg);
    }
  }

  build() {
    RelativeContainer() {
      Column() {
        Text('openjiuwen-napi M1')
          .fontSize(28)
          .fontWeight(FontWeight.Bold)
          .margin({ bottom: 24 })
        Text(this.result)
          .fontSize(40)
          .fontColor(this.result.endsWith('= 5') ? Color.Green : Color.Red)
      }
      .justifyContent(FlexAlign.Center)
    }
    .height('100%')
    .width('100%')
  }
}
