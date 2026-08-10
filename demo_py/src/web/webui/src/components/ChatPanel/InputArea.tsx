import { useState, useCallback, useRef, useEffect } from 'react';
import { useChatStore } from '../../stores';

interface InputAreaProps {
  onSubmit: (content: string) => void;
  onStop: () => void;
  isProcessing: boolean;
}

export function InputArea({ onSubmit, onStop, isProcessing }: InputAreaProps) {
  const [value, setValue] = useState('');
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  // One-shot fill signal from TestCasesPanel (or any caller): fill the textarea
  // WITHOUT submitting, so the user can edit then press Send. Consumed then
  // cleared so re-clicking the same case refills it.
  const pendingInput = useChatStore((s) => s.pendingInput);
  const setPendingInput = useChatStore((s) => s.setPendingInput);
  useEffect(() => {
    if (pendingInput == null || pendingInput === '') return;
    setValue(pendingInput);
    setPendingInput(null);
    // Focus + caret to end so the user can immediately type/append.
    requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (el) {
        el.focus();
        const len = el.value.length;
        el.setSelectionRange(len, len);
      }
    });
  }, [pendingInput, setPendingInput]);

  // Auto-resize textarea
  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = Math.min(el.scrollHeight, 200) + 'px';
  }, [value]);

  const handleSubmit = useCallback(() => {
    const trimmed = value.trim();
    if (!trimmed) return;
    onSubmit(trimmed);
    setValue('');
    if (textareaRef.current) {
      textareaRef.current.style.height = 'auto';
    }
  }, [value, onSubmit]);

  const handleKeyDown = useCallback((e: React.KeyboardEvent) => {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      handleSubmit();
    }
  }, [handleSubmit]);

  return (
    <div className="flex gap-3">
      <div className="flex-1 flex bg-bg rounded-lg border border-border">
        <textarea
          ref={textareaRef}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          onKeyDown={handleKeyDown}
          placeholder="Type your message... (Enter to send, Shift+Enter for newline)"
          className="flex-1 px-4 py-3 bg-transparent text-text border-none resize-none min-h-[48px] max-h-[200px] outline-none"
          rows={1}
          disabled={isProcessing}
        />
      </div>
      {isProcessing ? (
        <button
          onClick={onStop}
          className="px-6 py-3 bg-danger rounded-lg text-white font-semibold hover:bg-danger/80 transition-all flex items-center gap-2"
        >
          <span className="inline-block w-3 h-3 bg-white rounded-sm" />
          Stop
        </button>
      ) : (
        <button
          onClick={handleSubmit}
          disabled={!value.trim()}
          className="px-6 py-3 bg-accent rounded-lg text-white font-semibold hover:bg-accent-hover disabled:opacity-50 disabled:cursor-not-allowed transition-all"
        >
          Send
        </button>
      )}
    </div>
  );
}