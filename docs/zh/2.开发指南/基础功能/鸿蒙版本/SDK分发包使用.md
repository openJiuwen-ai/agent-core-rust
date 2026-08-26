# SDK 分发包使用（openjiuwen-napi.har）

面向 **app 开发者**的集成方式：`openjiuwen-napi` SDK 以 HAR（Harmony Archive）形式分发——一个 `openjiuwen.har` 文件同时提供原生 `.so`、ArkTS 类型声明和入口模块。你在自己的 HarmonyOS 应用工程里声明依赖 → `ohpm install` → `import * as jiuwen from 'openjiuwen'` 即可调用全部 NAPI 方法。

这是与[集成与构建](集成与构建.md)（把 `.so` 直接放进 `entry/libs/` 的示例工程方式）并列的正式发布形态，适合分发给第三方 app 开发者。`examples/demo_napi_hap` 就是走这条路的纯消费方示例。

## HAR 里有什么

`openjiuwen.har` 解包后（`.har` 是 gzip 打包的 tar，不是 zip）：

```
package/
├── oh-package.json5                     # 包元数据（name: openjiuwen）
├── libs/arm64-v8a/libjiuwenrust_napi.so # 交叉编译并 strip 后的原生库（ELF64 AArch64）
├── ets/modules.abc                      # 编译后的 ArkTS 入口
└── src/main/
    ├── ets/Index.d.ets                  # 入口类型（Index.ets 的 d.ts）
    └── cpp/types/libjiuwenrust_napi/
        ├── index.d.ts                   # 全部 NAPI 方法声明（84 个）
        └── oh-package.json5
```

关键点：入口 `Index.ets` 用**显式命名导出**把原生模块的函数转发出去（`export { add, createReActAgent, ... } from 'libjiuwenrust_napi.so'`）。所以消费方 import 包名 `openjiuwen` 就能拿到这些函数——**不能**用 `export *`（能编译但运行期每个函数都是 `undefined`）。

## 在应用里依赖 HAR

### 1. 拿到 .har

到 `crates/openjiuwen-napi/sdk/openjiuwen/build/default/outputs/default/openjiuwen.har`。自行构建见本文末尾「SDK 方如何产出 .har」。

### 2. 声明依赖

在你工程的 **entry 模块** `entry/oh-package.json5` 加 `file:` 依赖，指向 `.har` 的绝对路径：

```json5
{
  // ...
  "dependencies": {
    // Windows 路径示例；Linux/Mac 用正斜杠。路径相对 entry/ 模块所在目录。
    "openjiuwen": "file:../../../sdk/openjiuwen/build/default/outputs/default/openjiuwen.har"
  }
}
```

> 路径坑：`file:` 相对路径是相对**声明它的模块目录**（`entry/`），不是工程根目录。写错一层会解析到不存在的目录（报 `ohpm ERROR: ... does not exist`）。

### 3. ohpm install

在工程根目录（有 `oh-package.json5` 的那层）执行：

```bash
# DevEco 自带 ohpm；也可用绝对路径
<DevEco>/tools/ohpm/bin/ohpm install
```

装完后依赖落在 `oh_modules/.ohpm/openjiuwen@<hash>/oh_modules/openjiuwen/`，`.so` 与 `index.d.ts` 都在里面。

### 4. 开启 useNormalizedOHMUrl

在**工程根** `build-profile.json5` 的 `app.products[0].buildOption.strictMode` 加：

```json5
{
  "products": [
    {
      "name": "default",
      "compatibleSdkVersion": "5.0.0(12)",
      "targetSdkVersion": "5.0.0(12)",
      "runtimeOS": "HarmonyOS",
      "buildOption": {
        "strictMode": {
          "caseSensitiveCheck": true,
          "useNormalizedOHMUrl": true
        }
      }
    }
  ]
}
```

**必须开** `useNormalizedOHMUrl: true`。Bytecode HAR（`.har` 里是编译后的 `.abc`，不是源码）要求消费方开启，否则 hvigor 报 `00306046 Specification Limit Violation: Bytecode HAR not supported when useNormalizedOHMUrl is not true`。

### 5. 引入

```typescript
import * as jiuwen from 'openjiuwen';

// 直接调用，参数按 index.d.ts 的签名：
const agentId: string = jiuwen.createReActAgent('chat-agent-1', 'name', 'desc');
jiuwen.configure(agentId, JSON.stringify({ /* ReActAgentConfig */ }));
```

## 打包 HAP

与示例工程一致，PowerShell 设 `DEVECO_SDK_HOME`/`JAVA_HOME` 后：

```powershell
$env:DEVECO_SDK_HOME='C:\ProgramFiles\Huawei\DevEcoStudio\sdk'
$env:JAVA_HOME='C:\ProgramFiles\Huawei\DevEcoStudio\jbr'
$env:PATH=$env:JAVA_HOME+'\bin;'+$env:PATH
node 'C:\ProgramFiles\Huawei\DevEcoStudio\tools\hvigor\bin\hvigorw.js' assembleHap --mode module -p product=default -p buildMode=debug
```

hvigor 的 `ProcessLibs` 会从依赖的 HAR 里收集 `libs/<abi>/*.so` 打进 HAP（`package/libs/` → 应用 `libs/arm64-v8a/`），因而不需要在你的 entry 里再放 `.so` 或本地 `.d.ts`。

## 验证

- 构建后检查 HAP 里带了 `.so`：
  `unzip -l <your>.hap | grep libjiuwenrust_napi`
- 运行日志应有 `createReActAgent -> ...`、`agent ready`。若首个调用报 `TypeError: undefined is not callable`，说明你拿到的是一个错误构建的 HAR（入口用了 `export *`，而非显式导出）。

## 已知坑

- **`export *` 在运行期失效**：入口 `Index.ets` 若写成 `export * from 'libjiuwenrust_napi.so'`，编译通过、类型也能解析，但运行期每个函数都是 `undefined`。必须显式 `export { 名字列表 }`。
- **`.so` 在 HAR 里的位置**：必须在 HAR 模块根 `libs/<abi>/`。若 SDK 方误放到 `src/main/libs/`，hvigor 收集不到，产出的 HAR 里 `package/libs/` 为空、只有几 KB。
- **消费方不可残留本地 `.so`**：若你的 entry 同时有 `entry/libs/arm64-v8a/libjiuwenrust_napi.so`（或旧构建缓存），它会静默胜出、占位，导致打进来的是陈旧副本。清掉 `entry/libs/<abi>/` 与 `entry/build/default/intermediates/{libs,stripped_native_libs}`，让依赖 HAR 成为唯一来源。

## SDK 方如何产出 .har

在 `crates/openjiuwen-napi/` 下（Windows，PowerShell）：

```powershell
# 1) 交叉编译 + 现编译好的 .so + index.d.ts 到 sdk/ 的 libs/、types/（不需重编用 -SkipBuild）
.\dist.ps1 -SkipBuild

# 2) 打包 HAR
.\dist.ps1 -Har -SkipBuild
# 产物：sdk/openjiuwen/build/default/outputs/default/openjiuwen.har
```

`dist.ps1` 内部的 env-var 块（`CC`/`CXX`/`AR`/`CMAKE`/`NINJA`/`CMAKE_GENERATOR`）与交叉编译要点见[集成与构建](集成与构建.md)。注意：仓库是 cargo workspace，`target/` 在**仓库根**，不在 `crates/openjiuwen-napi/target/`；`dist.ps1` 已按此定位。

改了 Rust 侧代码后完整重建：`.\dist.ps1`（重编 + stage 新 `.so`/`.d.ts`）→ `.\dist.ps1 -Har -SkipBuild`（重打 HAR）→ 消费方重新 `ohpm install` 再 `assembleHap`。
