/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.sysop;

import com.openjiuwen.core.sysop.result.ListFilesResult;
import com.openjiuwen.core.sysop.result.ReadFileResult;
import com.openjiuwen.core.sysop.result.SearchFilesResult;
import com.openjiuwen.core.sysop.result.WriteFileResult;

import java.util.Map;

/**
 * Base file-system operation.
 * <p>
 * Slim version of agent-core-java's {@code BaseFsOperation}. Only the
 * non-streaming methods jiuwen_sa_java's harness tools actually call are
 * declared abstract: {@code readFile}, {@code writeFile}, {@code listFiles},
 * {@code searchFiles}. The streaming/upload/download variants are omitted
 * (jiuwen_sa_java never calls them).
 */
public abstract class BaseFsOperation extends BaseOperation {

    protected BaseFsOperation(String name, OperationMode mode, String description, Object runConfig) {
        super(name, mode, description, runConfig);
    }

    /** readFile 入参。 */
    public record ReadFileSpec(String path, String mode, Integer head, Integer tail, int[] lineRange,
            String encoding, int chunkSize, Map<String, Object> options) {
    }

    /** writeFile 入参。 */
    public record WriteFileSpec(String path, Object content, String mode, boolean prependNewline,
            boolean appendNewline, boolean createIfNotExist, String permissions, String encoding,
            Map<String, Object> options) {
    }

    /** listFiles 入参。 */
    public record ListFilesSpec(String path, boolean recursive, Integer maxDepth, String sortBy,
            boolean sortDescending, java.util.List<String> fileTypes, Map<String, Object> options) {
    }

    public abstract ReadFileResult readFile(ReadFileSpec spec);

    public abstract WriteFileResult writeFile(WriteFileSpec spec);

    public abstract ListFilesResult listFiles(ListFilesSpec spec);

    public abstract SearchFilesResult searchFiles(
            String path, String pattern, java.util.List<String> excludePatterns);
}
