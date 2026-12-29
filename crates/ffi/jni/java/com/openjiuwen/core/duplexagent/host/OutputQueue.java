package com.openjiuwen.core.duplexagent.host;

import java.util.ArrayDeque;
import java.util.HashMap;
import java.util.Map;
import java.util.Objects;
import java.util.function.Consumer;

/**
 * 按输出通道串行交付。宿主选择通道、何时放行和何时完成。队列不持有会话、线程或计时器。
 * 入队不会启动交付。release 只放行这一刻已入队的输出，异步完成也不会放行下一批。
 */
public final class OutputQueue<K> {
    private record Item(Object owner, Consumer<Runnable> send) {}
    private static final class Channel {
        final ArrayDeque<Item> held = new ArrayDeque<>();
        final ArrayDeque<Item> ready = new ArrayDeque<>();
        Item active;
        boolean pumping;
    }
    private final Map<K, Channel> channels = new HashMap<>();

    /** send 在队列锁外执行。交付成功、失败或取消时都应调用传入的完成回调。 */
    public synchronized void enqueue(K key, Object owner, Consumer<Runnable> send) {
        var item = new Item(Objects.requireNonNull(owner), Objects.requireNonNull(send));
        channels.computeIfAbsent(Objects.requireNonNull(key), ignored -> new Channel()).held.addLast(item);
    }

    /** 只撤回尚未开始的输出。复用业务 ID 时使用对象身份区分新旧请求。 */
    public synchronized void discard(K key, Object owner) {
        var channel = channels.get(key);
        if (channel == null) return;
        channel.held.removeIf(item -> item.owner == owner);
        channel.ready.removeIf(item -> item.owner == owner);
        removeIfIdle(key, channel);
    }

    /** 宿主关闭时丢弃全部待发项。在途交付的停止仍由宿主处理。 */
    public synchronized void clear(K key) {
        var channel = channels.get(key);
        if (channel == null) return;
        channel.held.clear();
        channel.ready.clear();
        removeIfIdle(key, channel);
    }

    public void release(K key) {
        Channel channel;
        synchronized (this) {
            channel = channels.get(key);
            if (channel == null) return;
            channel.ready.addAll(channel.held);
            channel.held.clear();
        }
        pump(key, channel);
    }

    private void removeIfIdle(K key, Channel channel) {
        if (channel.active == null && channel.ready.isEmpty() && channel.held.isEmpty())
            channels.remove(key, channel);
    }

    private void completed(K key, Channel channel, Item item) {
        synchronized (this) {
            if (channel.active != item) return;
            channel.active = null;
        }
        pump(key, channel);
    }

    // 同步回调沿用当前循环，异步回调接续循环。重复或迟到的完成通知不能释放下一条输出。
    private void pump(K key, Channel channel) {
        synchronized (this) {
            if (channel.pumping || channel.active != null || channels.get(key) != channel) return;
            channel.pumping = true;
        }
        RuntimeException failure = null;
        while (true) {
            Item next;
            synchronized (this) {
                if (channel.active != null || (next = channel.ready.pollFirst()) == null) {
                    channel.pumping = false;
                    removeIfIdle(key, channel);
                    break;
                }
                channel.active = next;
            }
            try {
                next.send.accept(() -> completed(key, channel, next));
            } catch (RuntimeException error) {
                completed(key, channel, next);
                if (failure == null) failure = error;
                else if (failure != error) failure.addSuppressed(error);
            }
        }
        if (failure != null) throw failure;
    }
}
