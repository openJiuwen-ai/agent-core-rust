/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.context.processor;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.context.ContextWindow;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.context.OffloadCapableContext;
import com.openjiuwen.core.context.schema.OffloadMessages;
import com.openjiuwen.core.foundation.llm.schema.AssistantMessage;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.core.foundation.llm.schema.ToolMessage;
import com.openjiuwen.core.sysop.SysOperation;
import com.openjiuwen.core.sysop.result.WriteFileResult;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.stream.Collectors;

/**
 * Abstract base class for all context-processing plug-ins.
 *
 * <p>A context processor can intervene at two life-cycle points:
 *
 * <ol>
 *   <li>When new messages are about to be added ({@link #onAddMessages})
 *   <li>When the context window is being materialized ({@link #onGetContextWindow})
 * </ol>
 *
 * Each processor decides <em>whether</em> to intervene via the corresponding {@code trigger_*}
 * method and, if so, <em>how</em> to intervene in the paired {@code on_*} method.
 *
 * <p>Mirrors Python's {@code ContextProcessor} from {@code processor/base.py}.
 */
public abstract class ContextProcessor {

  private static final String OFFLOAD_MESSAGE_HANDLE = "[[OFFLOAD: handle=%s, type=%s]]";
  private static final String OFFLOAD_MESSAGE_HANDLE_WITH_PATH = "[[OFFLOAD: type=%s, path=%s]]";
  private static final ObjectMapper MAPPER = new ObjectMapper();

  private final Object config;

  /**
   * Store the processor-specific configuration.
   *
   * @param config validated configuration object
   */
  protected ContextProcessor(Object config) {
    this.config = config;
  }

  // ------------------------------------------------------------------
  // Result record
  // ------------------------------------------------------------------

  /**
   * Result from a processor hook. Contains the processed messages and/or a modified context window.
   */
  public record ProcessResult(
      ContextEvent event, List<BaseMessage> messages, ContextWindow contextWindow) {
    /** Auto-generated for codecheck compliance. */
    public static ProcessResult ofMessages(ContextEvent event, List<BaseMessage> messages) {
      return new ProcessResult(event, messages, null);
    }

    /** Auto-generated for codecheck compliance. */
    public static ProcessResult ofContextWindow(ContextEvent event, ContextWindow contextWindow) {
      return new ProcessResult(event, null, contextWindow);
    }
  }

  // ------------------------------------------------------------------
  // Processing hooks (synchronous – Python async → Java sync)
  // ------------------------------------------------------------------

  /**
   * Transform or filter the <b>incoming</b> message batch.
   *
   * <p>Called only when {@link #triggerAddMessages} returned {@code true}. Default implementation
   * is a no-op pass-through.
   */
  public ProcessResult onAddMessages(ModelContext context, List<BaseMessage> messagesToAdd) {
    return ProcessResult.ofMessages(null, messagesToAdd);
  }

  /**
   * Mutate the <b>outgoing</b> context window (e.g. compress, reorder).
   *
   * <p>Called only when {@link #triggerGetContextWindow} returned {@code true}. Default
   * implementation is a no-op pass-through.
   */
  public ProcessResult onGetContextWindow(ModelContext context, ContextWindow contextWindow) {
    return ProcessResult.ofContextWindow(null, contextWindow);
  }

  // ------------------------------------------------------------------
  // Trigger hooks
  // ------------------------------------------------------------------

  /**
   * Return {@code true} if this processor wants to intervene <b>before</b> the messages are
   * appended to the context.
   */
  public boolean triggerAddMessages(ModelContext context, List<BaseMessage> messagesToAdd) {
    return false;
  }

  /**
   * Return {@code true} if this processor wants to intervene <b>before</b> the context window is
   * returned to the caller.
   */
  public boolean triggerGetContextWindow(ModelContext context, ContextWindow contextWindow) {
    return false;
  }

  // ------------------------------------------------------------------
  // State persistence
  // ------------------------------------------------------------------

  /** Restore internal state from a dictionary produced by {@link #saveState()}. */
  public abstract void loadState(Map<String, Object> state);

  /** Export internal state to a serialisable map. */
  public abstract Map<String, Object> saveState();

  // ------------------------------------------------------------------
  // Introspection
  // ------------------------------------------------------------------

  /**
   * Return the registered processor type string (the simple class name). Replaces Python's
   * metaclass-set {@code __processor_type}.
   */
  public String processorType() {
    return this.getClass().getSimpleName();
  }

  /** Read-only access to the validated configuration object. */
  @SuppressWarnings("unchecked")
  /** Auto-generated for codecheck compliance. */
  public <T> T getConfig() {
    return (T) config;
  }

  // ------------------------------------------------------------------
  // Offload helpers
  // ------------------------------------------------------------------

  /** 一次 offload 的上下文入参。 */
  protected record OffloadRequest(String role, String content, List<BaseMessage> messages,
      ModelContext context) {
  }

  /** offload 目标：句柄 / 类型 / 路径；字段为 null 时取默认值。 */
  protected record OffloadTarget(String handle, String type, String path) {
    static OffloadTarget defaults() {
      return new OffloadTarget(null, null, null);
    }
  }

  /** 便捷入口：内存存储 + 自动句柄 + 无额外字段。 */
  protected BaseMessage offloadMessages(String role, String content, List<BaseMessage> messages,
      ModelContext context) {
    return offloadMessages(new OffloadRequest(role, content, messages, context),
        OffloadTarget.defaults(), Map.of());
  }

  /**
   * offload 核心实现。
   *
   * @param request     角色 / 内容 / 消息 / 上下文
   * @param target      句柄、存储类型与目标路径
   * @param extraFields 需要从原消息保留的附加字段
   * @return 带 offload 标记的替换消息
   */
  protected BaseMessage offloadMessages(OffloadRequest request, OffloadTarget target,
      Map<String, Object> extraFields) {
    List<BaseMessage> messages = request.messages();
    if (messages == null || messages.isEmpty()) {
      throw new IllegalStateException("messages must not be empty");
    }
    String handle = resolveOffloadHandle(target);
    String type = target.type() == null || target.type().isEmpty() ? "in_memory" : target.type();

    if ("in_memory".equals(type)) {
      return offloadMessagesToMemory(request, handle, extraFields);
    }
    if ("filesystem".equals(type)) {
      return offloadToFilesystemOrMemory(request, target, handle, extraFields);
    }
    throw new IllegalStateException("unsupported offload type: " + type);
  }

  /**
   * 解析 offload 句柄：优先使用目标对象携带的句柄，缺失时生成随机句柄。
   *
   * @param target offload 目标
   * @return 非空的 offload 句柄
   */
  private static String resolveOffloadHandle(OffloadTarget target) {
    return target.handle() == null || target.handle().isEmpty()
        ? UUID.randomUUID().toString().replace("-", "")
        : target.handle();
  }

  /**
   * 按文件系统方式 offload；写文件失败时回退到内存存储。
   *
   * @param request     offload 请求
   * @param target      offload 目标（提供可选路径）
   * @param handle      offload 句柄
   * @param extraFields 需要从原消息保留的附加字段
   * @return 带 offload 标记的替换消息
   */
  private BaseMessage offloadToFilesystemOrMemory(OffloadRequest request, OffloadTarget target,
      String handle, Map<String, Object> extraFields) {
    ModelContext context = request.context();
    String sessionId = context != null ? context.sessionId() : "default_session_id";
    String workspaceDir = context != null ? context.workspaceDir() : "";
    String path = target.path();
    String effectivePath = path != null && !path.isBlank()
        ? path
        : generateOffloadPath(workspaceDir, sessionId, handle);
    boolean isWriteSuccess = writeOffloadToFile(sessionId, handle, effectivePath, request.messages(),
        context != null ? context.sysOperation() : null);
    if (!isWriteSuccess) {
      return offloadMessagesToMemory(request, handle, extraFields);
    }
    return offloadMessagesToFilesystem(
        request.role(), request.content(), handle, effectivePath, extraFields);
  }

  /** 内存 offload：把消息挂到上下文并返回带标记的替换消息。 */
  private static BaseMessage offloadMessagesToMemory(OffloadRequest request, String offloadHandle,
      Map<String, Object> extraFields) {
    String markedContent =
        request.content() + String.format(OFFLOAD_MESSAGE_HANDLE, offloadHandle, "in_memory");
    ModelContext context = request.context();
    if (context instanceof OffloadCapableContext offloadCapable) {
      offloadCapable.offloadMessages(offloadHandle, request.messages());
      return OffloadMessages.createOffloadMessage(
          request.role(), markedContent, offloadHandle, "in_memory", extraFields);
    }
    throw new IllegalStateException("context does not support offloading: " + context);
  }



  private static BaseMessage offloadMessagesToFilesystem(
      String role,
      String content,
      String offloadHandle,
      String offloadPath,
      Map<String, Object> extraFields) {
    String markedContent =
        offloadPath != null && !offloadPath.isBlank()
            ? content + String.format(OFFLOAD_MESSAGE_HANDLE_WITH_PATH, "filesystem", offloadPath)
            : content + String.format(OFFLOAD_MESSAGE_HANDLE, offloadHandle, "filesystem");
    return OffloadMessages.createOffloadMessage(
        role, markedContent, offloadHandle, "filesystem", extraFields);
  }

  /** Auto-generated for codecheck compliance. */
  protected static String generateOffloadPath(
      String workspaceDir, String sessionId, String offloadHandle) {
    if (workspaceDir != null && !workspaceDir.isBlank()) {
      return Paths.get(
              workspaceDir, "context", sessionId + "_context", "offload", offloadHandle + ".json")
          .toString();
    }
    return Paths.get("memory", "offloads", sessionId, offloadHandle + ".json").toString();
  }

  /** Auto-generated for codecheck compliance. */
  protected boolean writeOffloadToFile(
      String sessionId,
      String offloadHandle,
      String offloadPath,
      List<BaseMessage> messages,
      SysOperation sysOperation) {
    Map<String, Object> payload = new HashMap<>();
    payload.put("offload_handle", offloadHandle);
    payload.put("messages", messages.stream().map(this::messageToMap).collect(Collectors.toList()));
    try {
      String contentJson = MAPPER.writeValueAsString(payload);
      if (sysOperation == null) {
        return writeOffloadDirectly(offloadPath, contentJson);
      }
      return writeOffloadViaSysOperation(offloadPath, contentJson, sysOperation);
    } catch (IOException e) {
      return false;
    }
  }

  /**
   * 直接用本地文件系统写入 offload 内容；非绝对路径视为失败。
   *
   * @param offloadPath 目标路径
   * @param contentJson 待写入的 JSON 文本
   * @return 写入成功返回 true，路径不是绝对路径返回 false
   * @throws IOException 创建目录或写文件失败时抛出
   */
  private static boolean writeOffloadDirectly(String offloadPath, String contentJson)
      throws IOException {
    Path path = Paths.get(offloadPath);
    if (!path.isAbsolute()) {
      return false;
    }
    Files.createDirectories(path.getParent());
    Files.writeString(path, contentJson);
    return true;
  }

  /**
   * 通过系统操作门面写入 offload 内容。
   *
   * @param offloadPath  目标路径
   * @param contentJson  待写入的 JSON 文本
   * @param sysOperation 系统操作门面
   * @return 写入结果码为 0 时返回 true
   */
  private static boolean writeOffloadViaSysOperation(String offloadPath, String contentJson,
      SysOperation sysOperation) {
    WriteFileResult result =
        sysOperation
            .fs()
            .writeFile(new com.openjiuwen.core.sysop.BaseFsOperation.WriteFileSpec(
                offloadPath, contentJson, "text", false, false, true, "644", "utf-8", null));
    return result.getCode() == 0;
  }

  private Map<String, Object> messageToMap(BaseMessage message) {
    Map<String, Object> result = new HashMap<>();
    result.put("role", message.getRole());
    result.put("content", message.getContent());
    if (message.getName() != null) {
      result.put("name", message.getName());
    }
    if (message instanceof ToolMessage toolMessage && toolMessage.getToolCallId() != null) {
      result.put("tool_call_id", toolMessage.getToolCallId());
    }
    if (message instanceof AssistantMessage assistantMessage) {
      if (assistantMessage.getToolCalls() != null) {
        result.put("tool_calls", assistantMessage.getToolCalls());
      }
      if (assistantMessage.getUsageMetadata() != null) {
        result.put("usage_metadata", assistantMessage.getUsageMetadata());
      }
      if (assistantMessage.getFinishReason() != null) {
        result.put("finish_reason", assistantMessage.getFinishReason());
      }
      if (assistantMessage.getParserContent() != null) {
        result.put("parser_content", assistantMessage.getParserContent());
      }
      if (assistantMessage.getReasoningContent() != null) {
        result.put("reasoning_content", assistantMessage.getReasoningContent());
      }
    }
    return result;
  }
}
