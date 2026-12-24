"""隔离宿主的日志过滤器，在测试模块首次导入绑定前生效。"""

import os

# 显式设置 RUST_LOG 的行为由独立子进程用例覆盖。
os.environ.pop("RUST_LOG", None)
