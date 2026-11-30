package com.openjiuwen.harness.tools;

import com.openjiuwen.core.common.exception.ExceptionBoundary;
import com.openjiuwen.core.singleagent.skills.Skill;
import com.openjiuwen.core.sysop.SysOperation;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Supplier;

/**
 * Mirrors Python's {@code SkillTool} in {@code openjiuwen.harness.tools.skills.skill_tool}.
 */
public class SkillTool extends AbstractHarnessTool {

    private final Supplier<List<Skill>> getSkills;

    public SkillTool(SysOperation sysOperation, Supplier<List<Skill>> getSkills) {
        super(toolCard("skill_tool", "skill_tool", "Read the content of an enabled skill file."), sysOperation);
        this.getSkills = getSkills;
    }

    @Override
    public Object invoke(Map<String, Object> inputs, Map<String, Object> kwargs) {
        String skillName = stringValue(inputs.get("skill_name"));
        String requestedPath = stringValue(inputs.get("relative_file_path"));
        String relativeFilePath = requestedPath.isBlank() ? "SKILL.md" : requestedPath;
        Skill skill = findSkill(skillName);
        if (skill == null) {
            return new ToolOutput(false, null, "Skill not found: " + skillName);
        }
        // 读文件失败（含非法路径）按工具失败返回，不向上抛。
        return ExceptionBoundary.recover("skill_tool.read", t -> new ToolOutput(false, null, t.getMessage()),
                () -> {
                    Path filePath = Path.of(skill.getDirectory()).resolve(relativeFilePath);
                    String content = Files.readString(filePath, StandardCharsets.UTF_8);
                    Map<String, Object> data = new LinkedHashMap<>();
                    data.put("skill_directory", skill.getDirectory());
                    data.put("skill_content", content);
                    return new ToolOutput(true, data, null);
                });
    }

    private Skill findSkill(String name) {
        if (name == null || name.isBlank()) {
            throw new IllegalStateException("findSkill() returned no value");
        }
        String stripped = stripVersion(name);
        return getSkills.get().stream()
                .filter(skill -> {
                    String reg = skill.getName();
                    // Exact match, or match after stripping a trailing -<version>
                    // suffix (e.g. LLM passes "weather" but the registered folder
                    // name is "weather-1.0.0"). Matches both directions so a
                    // registered "weather" is also found by "weather-1.0.0".
                    return name.equals(reg)
                            || stripped.equals(stripVersion(reg))
                            || name.equals(stripVersion(reg))
                            || stripped.equals(reg);
                })
                .findFirst()
                .orElse(null);
    }

    /**
     * Strip a trailing semantic-version suffix (e.g. "-1.0.0", "-1.2.3-rc1")
     * from a folder-style skill name. "weather-1.0.0" → "weather".
     * Returns the input unchanged if there is no version suffix.
     */
    private static String stripVersion(String name) {
        if (name == null) return "";
        // Drop a trailing -<digits>(.<digits>)* (optional pre-release suffix).
        return name.replaceAll("-\\d+(\\.\\d+)*([-+].*)?$", "");
    }

    private String stringValue(Object value) {
        return value == null ? "" : String.valueOf(value).trim();
    }
}
