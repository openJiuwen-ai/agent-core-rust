/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.singleagent.skills;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Manages skill registration and retrieval.
 *
 * <p>Maintains a registry of skills and provides methods to register,
 * unregister, and query skills. Skills are loaded from YAML files containing
 * metadata such as name and description.</p>
 *
 * <p>Mirrors Python's {@code SkillManager} in
 * {@code openjiuwen.core.single_agent.skills.skill_manager}.</p>
 */
public class SkillManager {

    private final Map<String, Skill> registry = new LinkedHashMap<>();
    private String sysOperationId;
    private String description = "";

    public SkillManager(String sysOperationId) {
        this.sysOperationId = sysOperationId;
    }

    public void setSysOperationId(String sysOperationId) {
        this.sysOperationId = sysOperationId;
    }

    public String getSysOperationId() {
        return sysOperationId;
    }

    /**
     * Register skill(s) from path.
     *
     * @param skillPath path to the skill directory or file
     * @param sessionId session ID for file operations
     * @param overwrite whether to overwrite existing skills
     */
    public void register(String skillPath, String sessionId, boolean overwrite) {
        if (skillPath == null || skillPath.isEmpty()) {
            return;
        }
        try {
            registerRoot(Paths.get(skillPath), sessionId, overwrite);
        } catch (IllegalArgumentException error) {
            if (isDuplicateSkillError(error) && !overwrite) {
                return;
            }
            throw error;
        }
    }

    public void register(String skillPath) {
        register(skillPath, null, false);
    }

    /**
     * Register skill from a {@link Path} (mirrors Python's Path type).
     *
     * @param skillPath path to the skill directory or file
     * @param sessionId session ID for file operations
     * @param overwrite whether to overwrite existing skills
     */
    public void register(Path skillPath, String sessionId, boolean overwrite) {
        if (skillPath == null) {
            return;
        }
        registerRoot(skillPath, sessionId, overwrite);
    }

    /**
     * Register skill from a {@link Path} with defaults.
     */
    public void register(Path skillPath) {
        register(skillPath, null, false);
    }

    /**
     * Register skills from a list of paths.
     *
     * @param skillPaths list of paths to skill directories or files
     * @param sessionId  session ID for file operations
     * @param overwrite  whether to overwrite existing skills
     */
    public void register(List<String> skillPaths, String sessionId, boolean overwrite) {
        if (skillPaths == null || skillPaths.isEmpty()) {
            return;
        }
        for (String path : skillPaths) {
            register(path, sessionId, overwrite);
        }
    }

    /**
     * Register skills from a list of {@link Path} objects.
     *
     * @param skillPaths list of Path objects pointing to skill directories or files
     * @param sessionId  session ID for file operations
     * @param overwrite  whether to overwrite existing skills
     */
    public void registerPaths(List<Path> skillPaths, String sessionId, boolean overwrite) {
        if (skillPaths == null || skillPaths.isEmpty()) {
            return;
        }
        for (Path p : skillPaths) {
            registerRoot(p, sessionId, overwrite);
        }
    }

    /**
     * Register skills from a list of {@link Path} objects with defaults.
     */
    public void registerPaths(List<Path> skillPaths) {
        registerPaths(skillPaths, null, false);
    }

    /**
     * Register skill directory by scanning for Skill.md files.
     */
    private void registerRoot(Path root, String sessionId, boolean overwrite) {
        if (Files.isRegularFile(root)) {
            putSkill(createSkillFromPath(root), overwrite);
            return;
        }

        File dir = root.toFile();
        if (!dir.isDirectory()) {
            throw new FileNotFoundError("Skill path does not exist or is not readable: " + root);
        }

        // Python first treats the provided directory as a skill directory.
        Path skillMd = findSkillMarkdown(dir);
        if (skillMd != null) {
            putSkill(createSkillFromPath(skillMd), overwrite);
            return;
        }

        // Scan subdirectories for Skill.md
        for (File subdir : listSubdirs(dir)) {
            Path childSkillMd = findSkillMarkdown(subdir);
            if (childSkillMd != null) {
                putSkill(createSkillFromPath(childSkillMd), overwrite);
            }
        }
    }

    /** 注册单个技能；冲突且不允许覆盖时抛错，null 直接忽略。 */
    private void putSkill(Skill skill, boolean overwrite) {
        if (skill == null) {
            return;
        }
        if (!overwrite && registry.containsKey(skill.getName())) {
            throw new IllegalArgumentException("Skill already exists: " + skill.getName());
        }
        registry.put(skill.getName(), skill);
    }

    /** 列子目录；系统返回 null 时给空数组，免得调用方再判空嵌套。 */
    private static File[] listSubdirs(File dir) {
        File[] subdirs = dir.listFiles(File::isDirectory);
        return subdirs == null ? new File[0] : subdirs;
    }

    private Path findSkillMarkdown(File dir) {
        File[] files = dir.listFiles(file -> file.isFile() && "skill.md".equalsIgnoreCase(file.getName()));
        if (files == null || files.length == 0) {
            throw new IllegalStateException("findSkillMarkdown() returned no value");
        }
        return files[0].toPath();
    }

    /**
     * Create a Skill object from a Skill.md file path.
     */
    private Skill createSkillFromPath(Path path) {
        String descriptionText = loadDescription(path);
        Path skillDir = path.getParent();
        if (skillDir == null) {
            throw new IllegalArgumentException("Skill.md must have a parent directory: " + path);
        }
        return Skill.builder()
                .name(skillDir.getFileName().toString())
                .description(descriptionText)
                .directory(skillDir.toString())
                .build();
    }

    /**
     * Load description from YAML front matter in Skill.md file.
     */
    private String loadDescription(Path path) {
        try {
            String content = Files.readString(path);
            if (content == null || content.isBlank()) {
                throw new FileNotFoundError("Skill file content is empty: " + path);
            }
            String description = parseFrontMatterDescription(content);
            if (!description.isEmpty()) {
                return description;
            }
            throw new KeyError("description is required in skill front matter: " + path);
        } catch (IOException e) {
            throw new FileNotFoundError("Unable to read skill file: " + path, e);
        }
    }

    /** 从前置 YAML 块里取 description；取不到返回空串。 */
    private static String parseFrontMatterDescription(String content) {
        String description = "";
        if (content.startsWith("---")) {
            String[] parts = content.split("---", 3);
            if (parts.length >= 2) {
                description = findFrontMatterDescription(parts[1]);
            }
        }
        return description;
    }

    /**
     * 在前置 YAML 文本里查找 {@code description:} 行。
     *
     * @param yamlBlock 两条 {@code ---} 之间的 YAML 文本
     * @return description 的值；没有该行时返回空串
     */
    private static String findFrontMatterDescription(String yamlBlock) {
        for (String raw : yamlBlock.split("\n")) {
            String line = raw.trim();
            if (line.startsWith("description:")) {
                return line.substring("description:".length()).trim();
            }
        }
        return "";
    }

    /**
     * Unregister a skill by name.
     */
    public void unregister(String name) {
        registry.remove(name);
    }

    /**
     * Get skill by name.
     */
    public Skill get(String name) {
        return registry.get(name);
    }

    /**
     * Get all registered skills.
     */
    public List<Skill> getAll() {
        return new ArrayList<>(registry.values());
    }

    /**
     * Get all registered skill names.
     */
    public List<String> getNames() {
        return new ArrayList<>(registry.keySet());
    }

    /**
     * Check if a skill is registered.
     */
    public boolean has(String name) {
        return registry.containsKey(name);
    }

    /**
     * Clear all registered skills.
     */
    public void clear() {
        registry.clear();
    }

    /**
     * Get the number of registered skills.
     */
    public int count() {
        return registry.size();
    }

    public String getDescription() {
        return description;
    }

    public void setDescription(String description) {
        this.description = description;
    }

    public static class KeyError extends RuntimeException {
        public KeyError(String message) {
            super(message);
        }
    }

    public static class FileNotFoundError extends RuntimeException {
        public FileNotFoundError(String message) {
            super(message);
        }

        public FileNotFoundError(String message, Throwable cause) {
            super(message, cause);
        }
    }

    private static boolean isDuplicateSkillError(IllegalArgumentException error) {
        return error != null
                && error.getMessage() != null
                && error.getMessage().startsWith("Skill already exists: ");
    }
}
