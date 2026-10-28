// A single chat message bubble.
//
// Layout: user messages hug the right edge (purple), assistant messages hug
// the left (dark slate). The opposing side is pushed out with a flexible
// Blank. When the assistant is streaming or has a trace, a collapsible region
// shows reasoning + tool_call/tool_result items above the answer text.

import { ChatMessage, ChatTraceItem } from '../model/Types';

@Component
export struct MessageBubble {
  @Prop msg: ChatMessage;
  @State traceExpanded: boolean = false;   // collapse by default

  private traceLabel(item: ChatTraceItem): string {
    if (item.kind === 'reasoning') {
      return '思考';
    }
    if (item.kind === 'tool_call') {
      return '工具调用';
    }
    return '工具结果';
  }

  build() {
    Row() {
      if (this.msg.role === 'user') {
        Blank().layoutWeight(1)
      }

      Column() {
        // Collapsible trace region (reasoning + tool calls/results), only for
        // assistant messages that produced any trace items.
        if (this.msg.role === 'assistant' && this.msg.trace.length > 0) {
          Row() {
            Text(`思考过程 (${this.msg.trace.length})`)
              .fontSize(12)
              .fontColor('#94A3B8')
            Blank()
            Text(this.traceExpanded ? '收起 ▲' : '展开 ▼')
              .fontSize(12)
              .fontColor('#6D5DFB')
          }
          .width('100%')
          .padding({ left: 10, right: 10, top: 6, bottom: 6 })
          .onClick(() => { this.traceExpanded = !this.traceExpanded; })

          if (this.traceExpanded) {
            ForEach(this.msg.trace, (item: ChatTraceItem, index: number) => {
              Column() {
                Text(this.traceLabel(item))
                  .fontSize(11)
                  .fontColor('#7C3AED')
                  .margin({ bottom: 2 })
                Text(item.text)
                  .fontSize(12)
                  .fontColor('#94A3B8')
                  .width('100%')
              }
              .width('100%')
              .padding(8)
              .margin({ bottom: 4 })
              .backgroundColor('#0B1220')
              .borderRadius(8)
            }, (item: ChatTraceItem, index: number) => `${index}:${item.kind}`)
          }
        }

        // The bubble text. Streaming shows a cursor.
        Text(this.msg.text + (this.msg.streaming ? '▌' : ''))
          .fontSize(16)
          .fontColor('#F8FAFC')
          .padding(12)
          .borderRadius(14)
          .backgroundColor(this.msg.role === 'user' ? '#6D5DFB' : '#1E293B')
          .constraintSize({ maxWidth: '78%' })
      }
      .alignItems(this.msg.role === 'user' ? HorizontalAlign.End : HorizontalAlign.Start)
      .constraintSize({ maxWidth: '85%' })

      if (this.msg.role === 'assistant') {
        Blank().layoutWeight(1)
      }
    }
    .width('100%')
  }
}
