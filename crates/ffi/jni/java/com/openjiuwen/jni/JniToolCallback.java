package com.openjiuwen.jni;

/**
 * Interface for Java tool callbacks invoked by the Rust ReActAgent.
 *
 * When the Rust ReAct loop calls ability_manager.execute(), it invokes
 * the registered tool's invoke() method. For Java callback tools, this
 * interface is called via JNI.
 *
 * Input is passed as a JSON string; return value must also be a JSON string.
 */
public interface JniToolCallback {
    /**
     * Invoke the tool with JSON inputs.
     *
     * @param inputsJson JSON string containing tool input parameters
     * @return JSON string containing the tool result
     */
    String invoke(String inputsJson);
}
