//! 端侧会话的历史存储。会话邮箱串行发布快照，异步端口只替换整份检查点。
use super::*;
use crate::session::session::MessageCheckpoint;
use crate::store::checkpoint::SharedCheckpointer;
use tokio::sync::Mutex as AsyncMutex;

mod codec;

#[cfg(test)]
mod tests;

/// 同一宿主存储的一个作用域只允许一个活跃写入者。跨进程接管须先停止旧进程。
static WRITERS: Mutex<Vec<Weak<Writer>>> = Mutex::new(Vec::new());

// 与会话默认的持久化确认期限一致。停止或显式释放时也不能无限等待宿主存储。
const STORAGE_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) type UserText = dyn Fn(&Scope, &Message) -> PortResult<Option<String>> + Send + Sync;

#[derive(Default)]
struct Settings {
    started: bool,
    local: Option<(SharedCheckpointer, Arc<UserText>)>,
}

#[derive(Default)]
pub(super) struct Checkpoints {
    sessions: Mutex<HashMap<String, Arc<Writer>>>,
    settings: Mutex<Settings>,
}

impl Checkpoints {
    pub(super) fn configure(
        &self,
        store: SharedCheckpointer,
        texts: Arc<UserText>,
    ) -> Result<(), BaseError> {
        let mut settings = lock(&self.settings);
        if settings.started {
            return Err(controller_error("duplex history already started"));
        }
        settings.local = Some((store, texts));
        Ok(())
    }

    pub(super) fn start(&self) {
        lock(&self.settings).started = true;
    }

    pub(super) fn enabled(&self, default: bool) -> bool {
        default || lock(&self.settings).local.is_some()
    }

    /// 会话开始时锁定存储，避免后续轮次更换后端或让另一实例覆盖历史。
    pub(super) fn bind(&self, scope: &Scope, host: &HostSession) -> PortResult<Arc<Writer>> {
        // JSON 数组让含有分隔符的各字段也有唯一的编码，实例 UUID 和代号不参与寻址。
        let parts = [
            &scope.tenant_id,
            &scope.agent_id,
            &scope.device_id,
            &scope.session_id,
        ];
        let key = format!(
            "duplex/v1/{}",
            serde_json::to_string(&parts)
                .map_err(|_| PortError::invalid("invalid duplex checkpoint key"))?
        );
        let local = {
            let mut settings = lock(&self.settings);
            settings.started = true;
            settings.local.clone()
        };
        let (target, texts) = match local {
            Some((store, texts)) => (MessageCheckpoint::with_store(store, key), Some(texts)),
            None => (
                MessageCheckpoint::bind(host, key)
                    .ok_or_else(|| PortError::invalid("session checkpointer disabled"))?,
                None,
            ),
        };
        let mut sessions = lock(&self.sessions);
        if let Some(existing) = sessions.get(&scope.session_id) {
            if !existing.target.same_target(&target) {
                return Err(PortError::invalid(
                    "cannot change the checkpointer of a live session",
                ));
            }
            return Ok(existing.clone());
        }
        let mut writers = lock(&WRITERS);
        writers.retain(|item| item.strong_count() != 0);
        if writers
            .iter()
            .filter_map(Weak::upgrade)
            .any(|other| !other.closed.load(Ordering::Acquire) && other.target.same_target(&target))
        {
            return Err(PortError::invalid("duplex checkpoint already in use"));
        }
        let writer = Arc::new(Writer {
            target,
            texts,
            closed: AtomicBool::new(false),
            published: Mutex::default(),
            storage: AsyncMutex::default(),
        });
        writers.push(Arc::downgrade(&writer));
        sessions.insert(scope.session_id.clone(), writer.clone());
        Ok(writer)
    }

    /// 本地运行时的租户、设备和智能体固定，实例内仅需按会话 ID 查找。
    pub(super) fn get(&self, id: &str) -> Option<Arc<Writer>> {
        lock(&self.sessions).get(id).cloned()
    }

    /// 等待在途写入退出，再删除检查点并阻止迟到的写入重新创建记录。
    pub(super) async fn clear(&self, scope: &Scope) -> Result<(), BaseError> {
        let writer = match self.get(&scope.session_id) {
            Some(writer) => writer,
            None => {
                // 新建实例即便还没发起首轮，也可以显式删除默认存储中的旧记录。
                let host = HostSession::with_agent(Some(&scope.session_id), &scope.agent_id);
                self.bind(scope, &host).map_err(controller_error)?
            }
        };
        tokio::time::timeout(STORAGE_TIMEOUT, writer.clear())
            .await
            .map_err(|_| controller_error("duplex checkpoint clear timed out"))??;
        lock(&self.sessions).remove(&scope.session_id);
        Ok(())
    }

    /// 会话邮箱关闭后补存最后一次已发布的快照，随后允许新实例接管。
    pub(super) async fn stop(&self) {
        let sessions = std::mem::take(&mut *lock(&self.sessions));
        for writer in sessions.into_values() {
            match tokio::time::timeout(STORAGE_TIMEOUT, writer.finish()).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => log::warn!("duplex checkpoint flush failed: {error}"),
                Err(_) => log::warn!("duplex checkpoint flush timed out"),
            }
            writer.closed.store(true, Ordering::Release);
        }
    }
}

#[derive(Default)]
struct Published {
    snapshot: Snapshot,
    commit: String,
    pending: HashMap<String, (u64, Vec<String>)>,
}

#[derive(Default)]
struct Storage {
    confirmed: u64,
    // 超时可能发生在写入生效之后。结果未知时先读回核对，再处理下一次写入。
    uncertain: Option<(u64, String)>,
}

pub(super) struct Writer {
    target: MessageCheckpoint,
    texts: Option<Arc<UserText>>,
    closed: AtomicBool,
    published: Mutex<Published>,
    storage: AsyncMutex<Storage>,
}

impl Writer {
    // 迟到的转写只丰富本次读取副本。冻结请求、归档和持久化仍保留原始消息。
    pub(super) fn resolve_users(&self, scope: &Scope, rows: &mut [Message]) -> PortResult<()> {
        let Some(texts) = &self.texts else {
            return Ok(());
        };
        for row in rows.iter_mut().filter(|r| r.role == "U") {
            if let Some(text) = texts(scope, row)?.filter(|s| !s.trim().is_empty()) {
                row.content = text;
            }
        }
        Ok(())
    }

    async fn clear(&self) -> Result<(), BaseError> {
        let _io = self.storage.lock().await;
        self.target.clear().await?;
        self.closed.store(true, Ordering::Release);
        Ok(())
    }

    async fn finish(&self) -> PortResult<()> {
        let mut storage = self.storage.lock().await;
        let revision = lock(&self.published).snapshot.revision;
        self.flush(&mut storage, revision).await
    }

    fn ensure_open(&self) -> PortResult<()> {
        if self.closed.load(Ordering::Acquire) {
            return Err(PortError::invalid("duplex checkpoint closed"));
        }
        Ok(())
    }

    async fn read(&self) -> PortResult<(Snapshot, String)> {
        let stored = self.target.load().await.map_err(storage_error)?;
        match stored {
            Some(messages) => codec::decode(messages),
            None => Ok((Snapshot::default(), String::new())),
        }
    }

    /// 首次打开会话时恢复历史和持久化版本。
    pub(super) async fn load(&self, minimum: u64) -> PortResult<Snapshot> {
        let mut storage = self.storage.lock().await;
        self.ensure_open()?;
        let (snapshot, commit) = self.read().await?;
        if snapshot.revision < minimum {
            return Err(PortError::invalid(
                "duplex checkpoint below minimum revision",
            ));
        }
        storage.confirmed = snapshot.revision;
        *lock(&self.published) = Published {
            snapshot: snapshot.clone(),
            commit,
            pending: HashMap::new(),
        };
        Ok(snapshot)
    }

    /// 同步发布用于持久化的快照。读取会话历史统一走邮箱。
    pub(super) fn publish(&self, write: &Write) -> PortResult<()> {
        self.ensure_open()?;
        let mut published = lock(&self.published);
        published.snapshot = published
            .snapshot
            .append(&mut write.clone(), write.segment.clone())?;
        published.commit.clone_from(&write.commit_id);
        Ok(())
    }

    async fn resolve(&self, storage: &mut Storage) -> PortResult<()> {
        let Some((revision, commit)) = &storage.uncertain else {
            return Ok(());
        };
        let (stored, id) = self.read().await?;
        if stored.revision == *revision && id == *commit {
            storage.confirmed = *revision;
        } else if stored.revision != storage.confirmed {
            return Err(PortError::invalid("duplex checkpoint write conflict"));
        }
        storage.uncertain = None;
        Ok(())
    }

    async fn flush(&self, storage: &mut Storage, minimum: u64) -> PortResult<()> {
        self.ensure_open()?;
        self.resolve(storage).await?;
        if storage.confirmed >= minimum {
            return Ok(());
        }
        // 多个异步写可能逆序到达。提交的是连续追加的完整快照，高版本也涵盖此前所有分片。
        let (snapshot, commit) = {
            let published = lock(&self.published);
            (published.snapshot.clone(), published.commit.clone())
        };
        if snapshot.revision < minimum {
            return Err(PortError::invalid("unpublished duplex revision"));
        }
        let messages = codec::encode(&snapshot, &commit)?;
        storage.uncertain = Some((snapshot.revision, commit));
        self.target.save(messages).await.map_err(storage_error)?;
        storage.confirmed = snapshot.revision;
        storage.uncertain = None;
        Ok(())
    }

    /// 存储成功后才确认本次提交的所有分片。
    pub(super) async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        lock(&self.published).pending.insert(
            write.commit_id.clone(),
            (write.revision, write.parts.keys().cloned().collect()),
        );
        let mut storage = self.storage.lock().await;
        self.ensure_open()?;
        let duplicate = storage.confirmed >= write.revision;
        self.flush(&mut storage, write.revision).await?;
        lock(&self.published).pending.remove(&write.commit_id);
        let status = if duplicate { "DUPLICATE" } else { "APPLIED" };
        Ok(receipts(
            write.parts.keys().cloned(),
            status,
            write.revision,
        ))
    }

    /// 从存储核对上次写入，只有确定缺失的提交才允许修复。
    pub(super) async fn lookup(&self, commit: &str) -> PortResult<Receipts> {
        let mut storage = self.storage.lock().await;
        self.ensure_open()?;
        self.resolve(&mut storage).await?;
        let mut published = lock(&self.published);
        let Some((revision, keys)) = published.pending.remove(commit) else {
            return Ok(Receipts::new());
        };
        if storage.confirmed >= revision {
            return Ok(receipts(keys, "DUPLICATE", revision));
        }
        Ok(receipts(keys, "FAILED", revision))
    }
}

fn receipts(keys: impl IntoIterator<Item = String>, status: &str, revision: u64) -> Receipts {
    keys.into_iter()
        .map(|key| (key.clone(), Receipt::new(key, status, "", revision)))
        .collect()
}

fn storage_error(error: BaseError) -> PortError {
    PortError::invalid(format!("duplex checkpoint: {}", error.message()))
}
