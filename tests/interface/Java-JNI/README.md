# Java/JNI 接口测试工程（JUnit 5）

依据 `Java-JNI接口测试用例说明-完整版.md`（43 接口 / 2326 参数取值用例）生成。

## 运行
```
mvn test -Dtest="com.openjiuwen.test.if.*"
```

## 说明
- 每个接口一个测试类，`@ParameterizedTest` + `@MethodSource` 驱动参数取值用例；
- F=正常（assertDoesNotThrow）、B=边界（调通或按契约拒绝）、N=异常（assertThrows IllegalArgumentException）；
- 外部依赖（Redis/A2A/MCP/模型）用例需 `@Disabled` + 标注，当前 invoke 未接线的见类内 TODO。
