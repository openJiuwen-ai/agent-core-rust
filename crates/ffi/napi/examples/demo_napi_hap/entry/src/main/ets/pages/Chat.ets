// Main chat page — a豆包/千问-style streaming agent chat.
//
// On aboutToAppear: create + configure a ReAct agent (openjiuwen-napi
// agentCreate/configure; the config embeds a DashScope OpenAI-compatible
// LLM client so the agent can really answer — see config/LocalConfig.ets).
//
// On send: push a user bubble + an empty streaming assistant bubble, call
// `jiuwen.agentStream(...)`. The native tsfn invokes `onChunk(type, payloadJson)`
// on the ArkTS main thread per token; we accumulate text into the last bubble
// for a typing effect. `stream_end` marks completion; `error` surfaces failures.

import { hilog } from '@kit.PerformanceAnalysisKit';
import http from '@ohos.net.http';
import * as jiuwen from 'openjiuwen';
import { AGENT_ID, AGENT_NAME, AGENT_DESC, API_BASE, API_KEY, MODEL_NAME, MODEL_PROVIDER, buildAgentConfig, MCP_SERVERS, buildMcpConfig } from '../config/LocalConfig';
import { ChatMessage, ChatTraceItem, parseChunk } from '../model/Types';
import { MessageBubble } from '../components/MessageBubble';
import { registerDeviceInfoTool, startLocationRefresh } from '../tools/DeviceInfoTool';

const DOMAIN = 0x0000;
const TAG = 'JiuwenNapiChat';

@Entry
@Component
struct Chat {
  @State messages: ChatMessage[] = [];
  @State inputText: string = '';
  @State busy: boolean = false;
  @State status: string = '初始化中…';
  @State agentReady: boolean = false;
  @State mcpAttachedCount: number = 0;
  private scroller: Scroller = new Scroller();

  aboutToAppear(): void {
    hilog.info(DOMAIN, TAG, 'Chat aboutToAppear');
    try {
      // agentCreate(id, name, description) returns the agent id (raw string).
      const returnedId: string = jiuwen.agentCreate(AGENT_ID, AGENT_NAME, AGENT_DESC);
      hilog.info(DOMAIN, TAG, 'agentCreate -> %{public}s', returnedId);

      // agentConfigure(agentId, configJson) — embeds the LLM client; the agent
      // lazily builds the Model on first agentInvoke/agentStream (ensure_llm in
      // napi_react_agent.rs).
      jiuwen.agentConfigure(AGENT_ID, buildAgentConfig());
      // Attach MCP tools. Each streamable_http server: mcpCreate (sync, no
      // I/O) → mcpAttachToAgentAsync(connects + lists tools + registers each
      // as a McpTool on the agent's ability manager, on a tokio worker, NOT
      // the main thread). stdio servers can't run on-device (no child
      // process), so only the remote streamable_http servers from config are
      // wired here. Deferred to setTimeout(0) so the UI renders first; the
      // async path holds no main-thread time, so it can't trip the OHOS
      // THREAD_BLOCK_6S ANR that killed the sync version mid-attach.
      setTimeout(() => { this.attachMcpTools(); }, 0);
      // Register the ArkTS-implemented device-info callback tool. Unlike MCP
      // tools (which proxy to remote HTTP servers), this tool's logic executes
      // IN ArkTS — `agentAddCallbackTool` wraps an ArkTS fn as a Rust `Tool`; when
      // the agent calls it, the fn runs on the main thread (must return a JSON
      // string synchronously). Reads bluetooth state / wifi / storage / device
      // / battery via sync OHOS APIs; location switch is sync, real coords are
      // kept in a background-refreshed cache (the sync callback returns the
      // cache). The filesDir (the app sandbox) is captured here as the storage
      // path for statvfs — the free fn callback has no `this`/context later.
      registerDeviceInfoTool(AGENT_ID, getContext(this).filesDir);
      startLocationRefresh();
      this.agentReady = true;
      this.status = '就绪';
      this.messages.push({
        role: 'assistant',
        text: '你好！我是 JiuwenNapi 助手，有什么可以帮你？',
        streaming: false,
        ts: this.nowTs(),
        trace: [],
      });
      hilog.info(DOMAIN, TAG, 'agent ready');
      // Diagnostic: probe the LLM endpoint directly via ArkTS http (bypassing
      // Rust reqwest) to isolate network/TLS/auth issues from Rust-side ones.
      this.probeEndpoint();
      // Diagnostic 2: exercise jiuwen.modelCreate — it builds the Rust reqwest
      // client internally and RETURNS any error JSON to ArkTS (unlike stream,
      // whose worker swallows errors with `let _ =`). This surfaces the exact
      // Rust-side failure (e.g. reqwest Client::build TLS error) as a string.
      this.probeModelCreate();
      // B12 — reachability smoke: one representative face per NAPI capability
      // domain (B02–B11). See probeCapabilities() below.
      this.probeCapabilities();
    } catch (e) {
      const msg = e instanceof Error ? `${e.name}: ${e.message}` : String(e);
      this.status = '初始化失败';
      hilog.error(DOMAIN, TAG, 'agent init failed: %{public}s', msg);
    }
  }

  private attachMcpTools(): void {
    // Wire each configured streamable_http MCP server's tools onto the agent.
    //
    // IMPORTANT: this MUST be non-blocking. The earlier synchronous version
    // called jiuwen.mcpAttachToAgent (connect+list+register on the ArkTS main
    // thread) for each of the 5 servers; the chained HTTP round-trips held the
    // main thread >6s and tripped OHOS THREAD_BLOCK_6S, killing the app mid-
    // attach (mcp_stock was in flight when pid 37888 was killed). See memory
    // ohos-napi-tsfn-stream-callback: the only legal main-thread off-ramp is a
    // tsfn callback.
    //
    // mcpAttachToAgentAsync does exactly that: it returns immediately with
    // `{"result_type":"started"}` and runs connect+list+register on a tokio
    // worker, delivering the summary JSON to onDone (a tsfn call_js_cb on the
    // main thread) when each server finishes. All 5 servers are kicked off
    // in one synchronous loop — they run concurrently on the worker pool and
    // each resolves independently. mcpCreate stays synchronous (it only parses
    // the config + builds the client struct; no I/O, ~µs).
    hilog.info(DOMAIN, TAG, 'attachMcpTools: kicking off %{public}d servers (async)', MCP_SERVERS.length);
    for (const entry of MCP_SERVERS) {
      try {
        const cfgJson: string = buildMcpConfig(entry);
        const handle: number = jiuwen.mcpCreate(cfgJson);
        if (handle === 0) {
          hilog.error(DOMAIN, TAG, 'mcpCreate failed for %{public}s', entry.server_id);
          continue;
        }
        // retry=0, timeout=15s, onDone receives the summary JSON (or error
        // JSON). The callback runs on the main thread, so it can touch UI /
        // log freely; the heavy work happened on the worker.
        jiuwen.mcpAttachToAgentAsync(handle, AGENT_ID, 0, 15, (summary: string) => {
          let attachedCount: number = 0;
          try {
            const obj: Record<string, Object> = JSON.parse(summary) as Record<string, Object>;
            const arr = obj['attached'];
            if (Array.isArray(arr)) {
              attachedCount = (arr as Object[]).length;
            }
          } catch (_e) {
            // summary wasn't JSON (likely an error string) — attachedCount stays 0
          }
          this.mcpAttachedCount += attachedCount;
          hilog.info(DOMAIN, TAG, 'mcpAttachAsync %{public}s -> attached %{public}d tools (raw=%{public}s)',
            entry.server_id, attachedCount, summary.length > 200 ? summary.slice(0, 200) : summary);
        });
      } catch (e) {
        hilog.error(DOMAIN, TAG, 'mcpAttach %{public}s threw: %{public}s', entry.server_id, `${e}`);
      }
    }
  }

  private probeEndpoint(): void {
    hilog.info(DOMAIN, TAG, 'probeEndpoint: start POST to %{public}s', API_BASE + '/chat/completions');
    const req: http.HttpRequest = http.createHttp();
    const url: string = API_BASE + '/chat/completions';
    const bodyObj: Record<string, Object> = {};
    bodyObj['model'] = MODEL_NAME;
    bodyObj['max_tokens'] = 16;
    const msgs: Record<string, string>[] = [];
    const m: Record<string, string> = {};
    m['role'] = 'user';
    m['content'] = 'hi';
    msgs.push(m);
    bodyObj['messages'] = msgs;
    const header: Record<string, string> = {};
    header['Content-Type'] = 'application/json';
    header['Authorization'] = 'Bearer ' + API_KEY;
    req.request(url, {
      method: http.RequestMethod.POST,
      header: header,
      extraData: JSON.stringify(bodyObj),
      connectTimeout: 15000,
      readTimeout: 30000,
      expectDataType: http.HttpDataType.STRING,
    }).then((resp: http.HttpResponse) => {
      hilog.info(DOMAIN, TAG, 'probeEndpoint: status=%{public}d body=%{public}s', resp.responseCode,
        typeof resp.result === 'string' ? resp.result.slice(0, 500) : '(non-string)');
    }).catch((e: Error) => {
      hilog.error(DOMAIN, TAG, 'probeEndpoint: FAILED %{public}s: %{public}s', `${e.name}`, `${e.message}`);
    });
  }

  private probeModelCreate(): void {
    // modelCreate(clientConfigJson, requestConfigJson) — builds the Rust
    // reqwest client. The return value carries any error JSON, so we can see
    // the exact Rust-side failure here (stream's worker swallows errors).
    const cc: Record<string, Object> = {};
    cc['client_id'] = AGENT_ID + '-client';
    cc['client_provider'] = MODEL_PROVIDER;
    cc['api_key'] = API_KEY;
    cc['api_base'] = API_BASE;
    cc['verify_ssl'] = false;
    const rc: Record<string, Object> = {};
    rc['model'] = MODEL_NAME;
    const clientJson: string = JSON.stringify(cc);
    const reqJson: string = JSON.stringify(rc);
    try {
      const result: string = jiuwen.modelCreate(clientJson, reqJson);
      hilog.info(DOMAIN, TAG, 'probeModelCreate: result=%{public}s',
        result.length > 400 ? result.slice(0, 400) : result);
    } catch (e) {
      hilog.error(DOMAIN, TAG, 'probeModelCreate: threw %{public}s', `${e}`);
    }
  }

  private nowTs(): number {
    // ArkTS allows Date.now(); used as a ForEach key component + ordering hint.
    return Date.now();
  }

  // B12 — capability smoke. Exercises one representative face per NAPI
  // capability domain added in B02–B11 so a device run prints proof that each
  // domain is reachable through the HAR. Every call is side-effect-free and
  // needs no network / LLM (faces that need a live remote — a2aClient,
  // a2aServer, remoteAgentAccess, the mem0 provider — are exercised by their
  // own flows, not here). Each call is isolated so one failure can't abort the
  // rest. Messages land in hilog under tag JiuwenNapiChat with a `smoke[...]`.
  private probeCapabilities(): void {
    const log = (domain: string, detail: string): void => {
      hilog.info(DOMAIN, TAG, 'smoke[%{public}s] %{public}s', domain, detail);
    };
    // runner — lifecycle probe + config read (B09).
    try {
      log('runner', `isStarted=${jiuwen.runnerIsStarted()} config=${jiuwen.runnerGetConfig().slice(0, 80)}`);
    } catch (e) { log('runner', `ERR ${e}`); }
    // plugin — ABI version (B11, pure; no .so loaded ⇒ version is the constant).
    try {
      log('plugin', `abiVersion=${jiuwen.pluginGetAbiVersion()}`);
    } catch (e) { log('plugin', `ERR ${e}`); }
    // duplexagent — process-level stream-bridge probes (B03).
    try {
      log('duplex', `list=${jiuwen.duplexAgentList().slice(0, 80)} hasEmitter=${jiuwen.duplexAgentHasEmitter()}`);
    } catch (e) { log('duplex', `ERR ${e}`); }
    // tools — ToolCard → OpenAI function declaration (B09/B10).
    const cardJson: string =
      '{"name":"demo_echo","description":"echo tool","input_params":{"q":{"type":"string"}}}';
    try {
      log('tools', `openaiTool=${jiuwen.toolBuildOpenaiTool(cardJson).slice(0, 120)}`);
    } catch (e) { log('tools', `ERR ${e}`); }
    // common — log level (B10).
    try {
      jiuwen.commonSetLogLevel(20);
      log('common', 'setLogLevel(20) ok');
    } catch (e) { log('common', `ERR ${e}`); }
    // context — engine handle lifecycle (B01/B10).
    try {
      const ce: string = jiuwen.contextEngineCreate('');
      jiuwen.contextEngineDispose(ce);
      log('context', `engineCreate+dispose ok handle=${ce}`);
    } catch (e) { log('context', `ERR ${e}`); }
    // sysOperation — runtime lifecycle (B01 面).
    try {
      const h: number = jiuwen.sysOperationCreate('{}');
      jiuwen.sysOperationDestroy(h);
      log('sysOperation', `create+destroy ok handle=${h}`);
    } catch (e) { log('sysOperation', `ERR ${e}`); }
    // store/kv — in-process backend round-trip (B06).
    try {
      const h: number = jiuwen.kvConnect('{"type":"in_process"}');
      jiuwen.kvPut(h, 'demo', '{"n":1}');
      const got: string = jiuwen.kvGet(h, 'demo');
      jiuwen.kvDispose(h);
      log('kv', `put/get ok value=${got}`);
    } catch (e) { log('kv', `ERR ${e}`); }
    // store/checkpoint — in-memory save/load round-trip (B06).
    try {
      const h: number = jiuwen.checkpointCreate('{"type":"in_memory"}');
      jiuwen.checkpointSave(h, 'demo-session', '{"k":1}');
      const back: string = jiuwen.checkpointLoad(h, 'demo-session');
      jiuwen.checkpointDispose(h);
      log('checkpoint', `save/load ok value=${back}`);
    } catch (e) { log('checkpoint', `ERR ${e}`); }
    // workflow — create/destroy handle (B05).
    try {
      const h: number = jiuwen.workflowCreate(
        '{"id":"demo_wf","name":"DemoWorkflow","description":"B12 smoke"}');
      jiuwen.workflowDestroy(h);
      log('workflow', `create+destroy ok handle=${h}`);
    } catch (e) { log('workflow', `ERR ${e}`); }
    // multiAgent — handoff team create/destroy (B07).
    try {
      const h: number = jiuwen.multiAgentCreate(
        '{"kind":"handoff","card":{"id":"demo_team","name":"DemoTeam","description":"B12 smoke"}}');
      jiuwen.multiAgentDestroy(h);
      log('multiAgent', `create+destroy ok handle=${h}`);
    } catch (e) { log('multiAgent', `ERR ${e}`); }
    // session — process-level state read; missing key ⇒ "null" (B09).
    try {
      log('session', `getState=${jiuwen.sessionGetState('demo-session', 'deviceId')}`);
    } catch (e) { log('session', `ERR ${e}`); }
  }

  private send(): void {
    const q: string = this.inputText.trim();
    if (q.length === 0 || this.busy || !this.agentReady) {
      return;
    }
    this.busy = true;
    this.status = '生成中…';
    const ts: number = this.nowTs();
    this.messages.push({ role: 'user', text: q, streaming: false, ts, trace: [] });
    // Empty assistant bubble — chunks fill it.
    this.messages.push({ role: 'assistant', text: '', streaming: true, ts: ts + 1, trace: [] });
    this.inputText = '';
    this.scrollToEnd();

    // agentStream(agentId, inputsJson, conversationId, onChunk) -> "started" (tsfn
    // async; chunk data flows via onChunk on the main thread). conversation_id
    // empty -> core generates a UUID.
    const inputs: string = JSON.stringify({ query: q });
    try {
      const started: string = jiuwen.agentStream(AGENT_ID, inputs, '',
        (type_: string, payloadJson: string) => {
          this.handleChunk(type_, payloadJson);
        });
      hilog.info(DOMAIN, TAG, 'stream started: %{public}s', started);
    } catch (e) {
      const msg = e instanceof Error ? `${e.name}: ${e.message}` : String(e);
      hilog.error(DOMAIN, TAG, 'stream threw: %{public}s', msg);
      this.finalizeLast(`(调用失败: ${msg})`);
    }
  }

  private handleChunk(type_: string, payloadJson: string): void {
    // Trace every chunk frame for diagnostics (Rust log isn't bridged to hilog,
    // so the only visibility into the stream is what reaches ArkTS here).
    hilog.info(DOMAIN, TAG, 'chunk type=%{public}s payload=%{public}s', type_,
      payloadJson.length > 200 ? payloadJson.slice(0, 200) : payloadJson);
    const parsed = parseChunk(type_, payloadJson);
    const lastIdx: number = this.messages.length - 1;
    const last: ChatMessage | undefined = lastIdx >= 0 ? this.messages[lastIdx] : undefined;
    if (last === undefined || last.role !== 'assistant') {
      return;
    }
    const cur: ChatMessage = last;

    switch (parsed.mode) {
      case 'append': {
        if (parsed.text.length > 0) {
          const updated: ChatMessage = {
            role: cur.role,
            text: cur.text + parsed.text,
            streaming: true,
            ts: cur.ts,
            trace: cur.trace,
          };
          this.messages[lastIdx] = updated;
          this.scrollToEnd();
        }
        break;
      }
      case 'replace': {
        // `answer` frame: the final complete text. Overwrite to guard against
        // any token-accumulation drift.
        const updated: ChatMessage = {
          role: cur.role,
          text: parsed.text,
          streaming: true,
          ts: cur.ts,
          trace: cur.trace,
        };
        this.messages[lastIdx] = updated;
        break;
      }
      case 'error': {
        this.finalizeLast(`(错误: ${parsed.text})`);
        hilog.error(DOMAIN, TAG, 'stream error frame: %{public}s', parsed.text);
        break;
      }
      case 'end': {
        // stream_end — finalize the bubble.
        this.finalizeLast(cur.text);
        break;
      }
      case 'ignore': {
        // Reasoning/tool frames — push into the trace region if present.
        if (parsed.trace !== null) {
          const newTrace: ChatTraceItem[] = cur.trace.slice();
          newTrace.push(parsed.trace);
          this.messages[lastIdx] = {
            role: cur.role,
            text: cur.text,
            streaming: cur.streaming,
            ts: cur.ts,
            trace: newTrace,
          };
        }
        break;
      }
    }
  }

  private finalizeLast(finalText: string): void {
    const lastIdx: number = this.messages.length - 1;
    if (lastIdx < 0) {
      return;
    }
    const last: ChatMessage | undefined = this.messages[lastIdx];
    if (last === undefined || last.role !== 'assistant') {
      return;
    }
    this.messages[lastIdx] = {
      role: last.role,
      text: finalText,
      streaming: false,
      ts: last.ts,
      trace: last.trace,
    };
    this.busy = false;
    this.status = '就绪';
  }

  private scrollToEnd(): void {
    // Let one frame pass so the List lays out the new item before scrolling.
    setTimeout(() => {
      try {
        this.scroller.scrollEdge(Edge.Bottom);
      } catch (_e) {
        // ignore — layout not ready yet
      }
    }, 50);
  }

  build() {
    Column() {
      // Top bar.
      Row() {
        Text('JiuwenNapi')
          .fontSize(20)
          .fontWeight(FontWeight.Bold)
          .fontColor('#F8FAFC')
        Blank()
        Text(this.status)
          .fontSize(13)
          .fontColor(this.busy ? '#FBBF24' : '#4ADE80')
      }
      .width('100%')
      .height(56)
      .padding({ left: 20, right: 20 })
      .backgroundColor('#0B1220')

      // Message list.
      List({ scroller: this.scroller, space: 14 }) {
        ForEach(this.messages, (msg: ChatMessage, index: number) => {
          ListItem() {
            MessageBubble({ msg: msg })
          }
          // keyGenerator MUST vary with the bubble content during streaming —
          // if the key is stable (index+ts only), ArkTS ForEach treats the
          // ListItem as unchanged across @State element-reassignment and skips
          // re-rendering, so streamed tokens never appear. Including the
          // streaming flag + text length makes every append a new key → the
          // bubble re-renders and the typing effect is visible.
        }, (msg: ChatMessage, index: number) => `${index}:${msg.ts}:${msg.streaming ? 1 : 0}:${msg.text.length}`)
      }
      .layoutWeight(1)
      .width('100%')
      .padding({ left: 14, right: 14, top: 10, bottom: 10 })
      .backgroundColor('#0F172A')

      // Bottom input bar.
      Row() {
        TextInput({ placeholder: '输入消息…', text: this.inputText })
          .onChange((v: string) => { this.inputText = v; })
          .onSubmit(() => { this.send(); })
          .layoutWeight(1)
          .height(44)
          .backgroundColor('#1E293B')
          .fontColor('#F8FAFC')
          .placeholderColor('#64748B')
          .borderRadius(22)
          .padding({ left: 16, right: 16 })
        Button(this.busy ? '…' : '发送')
          .height(44)
          .margin({ left: 10 })
          .backgroundColor(this.busy ? '#475569' : '#6D5DFB')
          .fontColor('#FFFFFF')
          .borderRadius(22)
          .enabled(!this.busy && this.agentReady)
          .onClick(() => { this.send(); })
      }
      .width('100%')
      .padding({ left: 12, right: 12, bottom: 16, top: 10 })
      .backgroundColor('#0B1220')
    }
    .width('100%')
    .height('100%')
  }
}
