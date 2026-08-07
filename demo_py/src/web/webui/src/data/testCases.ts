// 测试用例数据源。按分组组织；点击某用例 → 填入聊天输入框（不自动发送）。
// 增删用例直接编辑本文件即可，无需动组件逻辑。
//
// 每条用例就是一个字符串：既是按钮上显示的文本，也是点击后填入聊天框的
// 原文（按钮用单行省略截断，悬停 title 显示完整原文）。

export interface TestCaseGroup {
  group: string;
  cases: string[];
}

export const TEST_CASES: TestCaseGroup[] = [
  {
    group: 'MCP',
    cases: [
      '帮我看下cpu占有率，硬盘大小，网络情况',
      '把聊聊天记录整理成md文件',
      '搜索一下Mate80的价格，并写md文件',
      '纽约时间是多少，纽约比北京时间慢几个小时',
    ],
  },
  {
    group: 'SKILL',
    cases: [
      '用imap-smtp-email 这个skill给我163邮箱发送一个邮件',
      '用weather skill查一下上海未来5天的天气',
      '看一下我的工具列表，用pptx skill写成一个ppt文件',
      '用akshare-stock 看塞力斯半年的股票走势',
      '把我的电脑配置，写成docx文档',
    ],
  },
  {
    group: 'A2A',
    cases: [
      '导航从西安到武汉，骑行从天安门到清华大学，现在西安华为基地到西安北站是否堵车',
      '看下我电脑的硬盘使用情况，我cpu使用率高吗',
    ],
  },
  {
    group: '其他',
    cases: [
      '我叫什么名字，喜欢吃什么',
      '我们最近都聊过什么话题',
    ],
  },
];
