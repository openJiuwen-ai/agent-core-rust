export function ThinkingIndicator() {
  return (
    <div className="flex justify-start animate-rise">
      <div className="px-4 py-3 bg-secondary border border-border rounded-2xl">
        <div className="flex items-center gap-3">
          <div className="w-4 h-4 border-2 border-border border-t-accent rounded-full animate-spin" />
          <span className="text-accent text-sm">Thinking...</span>
          <div className="flex gap-1">
            <span className="w-2 h-2 bg-accent rounded-full animate-bounce" style={{ animationDelay: '0ms' }} />
            <span className="w-2 h-2 bg-accent rounded-full animate-bounce" style={{ animationDelay: '150ms' }} />
            <span className="w-2 h-2 bg-accent rounded-full animate-bounce" style={{ animationDelay: '300ms' }} />
          </div>
        </div>
      </div>
    </div>
  );
}