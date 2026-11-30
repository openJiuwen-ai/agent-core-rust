# review-extension HTML 格式

写回 `代码梳理/review-extension-*.html` 时遵循此格式。  
徽章语义见 [status-glossary.md](status-glossary.md)。

## 表列（每个 package section）

```html
<thead>
  <tr>
    <th>文件</th>
    <th>行数</th>
    <th>必要</th>
    <th>Rust</th>
    <th>JNI</th>
    <th>状态</th>
  </tr>
</thead>
```

- **文件**：`<a class="path" href="#file-...">相对路径</a>`
- **必要 / Rust / JNI / 状态**：只用词典中的徽章；未梳理用 `—`

徽章 class：`badge keep|drop|unclear|aligned|partial|stub|missing|ok|sink|na|legacy|done|wip`

## 详情卡片模板（作用必填）

**位置**：插在对应文件行 **正下方**（同一 `<tbody>` 内的详情行），不要堆在整张表末尾。

```html
<tr id="row-file-...-Foo">…文件行…</tr>
<tr class="card-row" data-card="file-...-Foo">
  <td colspan="8">
    <article class="card" id="file-...-Foo" data-back="row-file-...-Foo">
      …
    </article>
  </td>
</tr>
```

- 默认隐藏：`tr.card-row { display:none }`；点文件名后脚本给该行加 `.is-open`
- `colspan` 与表头列数一致（Review A 当前为 8）
- 非表内锚点（如 Rust-only 说明 `<p id="row-…">`）用 `<div class="card-row">` 紧跟其后

字段顺序固定；**`作用` 必须在最前**，且通过 SKILL 里的质量条。

```html
<tr id="row-file-core-duplexagent-schema-MessageMetadataKeys">…</tr>
<tr class="card-row" data-card="file-core-duplexagent-schema-MessageMetadataKeys">
  <td colspan="8">
<article class="card" id="file-core-duplexagent-schema-MessageMetadataKeys"
         data-back="row-file-core-duplexagent-schema-MessageMetadataKeys">
  <div class="card-head">
    <div>
      <h3>MessageMetadataKeys</h3>
      <p class="card-path">core/duplexagent/schema/MessageMetadataKeys.java</p>
    </div>
    <button type="button" class="card-close" data-close>关闭</button>
  </div>
  <dl class="grid">
    <dt>作用</dt>
    <dd>
      给会话里每条消息的 <code>metadata</code> 规定统一字段名，让编排各段能读写同一套标记：
      例如用 <code>task_ref</code> 把 UA/TA 消息归到某个任务，用 <code>model_call_ephemeral</code>
      标记「仅本次模型调用、尚未提交会话」的临时消息，用 <code>event_id</code> 做跨日志关联。
      类本身只有常量、无运行逻辑；真正打标在 MessageStamper，读取方包括占位服务与 React 过滤等。
    </dd>
    <dt>必要</dt>
    <dd><span class="badge keep">keep</span> 活路径与编译依赖都认这些 key 字符串</dd>
    <dt>身份</dt><dd>contract, internal</dd>
    <dt>对外</dt><dd>否（Demo 不直接 import；框架内 MessageStamper 等引用）</dd>
    <dt>Rust</dt>
    <dd>
      <span class="badge aligned">aligned</span>
      <code>duplexagent/schema/keys.rs</code>
      （与 InFlightDelegationKeys / PendingRemoteDelegationKeys 合并；6 常量一致）
    </dd>
    <dt>JNI 薄壳 Java</dt>
    <dd><code>openjiuwen-jni/java/.../schema/MessageMetadataKeys.java</code>（同内容常量类）</dd>
    <dt>JNI 桥</dt>
    <dd><span class="badge na">jni-na</span> 纯字符串契约，无 native</dd>
    <dt>行为要点</dt>
    <dd>
      <ul>
        <li>6 个 key：task_ref / uata_tag / ua_turn_seq / model_call_ephemeral / background_completion / event_id</li>
        <li>Java 调用：MessageStamper 再导出；InFlightPlaceholderService 读 TASK_REF_KEY</li>
        <li>Rust：message_stamper、ua_commit_helper、task_scoped_model_filter_rail、react_loop 等</li>
      </ul>
    </dd>
    <dt>迁移建议</dt>
    <dd>保留 Java 常量类供编译；对齐以 <code>keys.rs</code> 字面量为准；勿加 JNI</dd>
  </dl>
  <p class="back"><a href="#row-file-core-duplexagent-schema-MessageMetadataKeys" data-close>↑ 返回表格</a></p>
</article>
  </td>
</tr>
```

逻辑类示例（节选「作用」写法）：

```html
<dt>作用</dt>
<dd>
  MCP 长程异步任务的运行时上下文：创建后登记到进程内 live 表，后台轮询 tasks/get，
  把进度/input_required/终态写回会话；cancel 时按 task_id 查表打断。
  处在 AsyncMcpTool 提交之后、进度事件与结果 sink 之前。
</dd>
```

`id` 规则：`file-` + 相对 `com/openjiuwen/` 的路径，`/` → `-`，去 `.java`。

## 图例块（页内须有释义，不能只列徽章名）

```html
<section class="sec" id="details-legend">
  <h2>图例</h2>
  <ul class="legend-list">
    <li><b>必要</b>
      <span class="badge keep">keep</span> 框架仍需要该角色/契约 ·
      <span class="badge drop">drop</span> 可删或合并 ·
      <span class="badge unclear">unclear</span> 证据不足勿猜删
    </li>
    <li><b>Rust</b>
      <span class="badge aligned">aligned</span> 已对齐 ·
      <span class="badge partial">partial</span> 迁了一部分 ·
      <span class="badge stub">stub</span> 有文件但是空壳/占位 ·
      <span class="badge missing">missing</span> core 无对应
    </li>
    <li><b>JNI</b>（Java 是否要经「插座」调进 Rust）
      <span class="badge ok">ok</span> 需要且已有合理跨语言桥（入口/回调/控制面） ·
      <span class="badge sink">sink</span> 现有桥多余，逻辑应只留在 core ·
      <span class="badge missing">missing</span> 对外仍需要桥，但还没接上 ·
      <span class="badge na">n/a</span> 不适用：纯常量/POJO/接口，或逻辑只在 Rust 内部互调；Java 与 Rust 各用各的，不必再挂 JNI 方法 ·
      <span class="badge legacy">legacy</span> 历史遗留：代码里还能看到 JNI/薄壳，但当前 rust 模式主链路已经不经过它（别再扩展，优先择机删除）
    </li>
    <li><b>状态</b>
      <span class="badge done">done</span> 卡片含「作用」且写完 ·
      <span class="badge wip">wip</span> 半成品 · — 未梳理
    </li>
  </ul>
  <p class="sub">详情词典：<code>.cursor/skills/java-rust-file-review/status-glossary.md</code></p>
</section>
```

配套 CSS：

```css
.legend-list {
  margin: .4rem 0 0; padding-left: 1.1rem; color: var(--muted); font-size: .88rem;
}
.legend-list li { margin: .35rem 0; }
.legend-list b { color: var(--text); font-weight: 600; }
```

## 必需卡片 CSS

（与现有 review HTML 一致即可；若缺 `badge.stub` 颜色，与 `partial` 同用警告色。）

```css
.badge.partial,.badge.wip,.badge.unclear,.badge.legacy,.badge.stub {
  color: #e0c36a; border-color: #5a4e2d;
}
```

## 未梳理行

```html
<td class="s">—</td><td class="s">—</td><td class="s">—</td><td class="s">—</td>
```

不要虚构映射；没有合格「作用」不要标 `done`。
