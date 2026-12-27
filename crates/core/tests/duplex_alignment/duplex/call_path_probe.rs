use super::*;
pub(super) struct Echo;
impl Model for Echo {
    fn generate(&self, input: RoundInput, sink: FrameSink) -> Handle {
        Handle::spawn(move |_| async move {
            let text = input.input[0].content.clone();
            sink.accept(frame(1, &text, vec![]));
        })
    }
}
