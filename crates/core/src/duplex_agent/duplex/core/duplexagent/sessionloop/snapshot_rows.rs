//! 历史按不可变块共享。分支只复制尾块的引用，序列化仍为普通消息数组。
use super::super::session_api::{Attributes, Message, PortError, PortResult, Snapshot};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    ops::{Deref, Index, Range, RangeFrom, RangeFull, RangeInclusive, RangeTo, RangeToInclusive},
    sync::{Arc, OnceLock},
};

const BLOCK: usize = 128;
type Block = Arc<[Arc<Message>]>;

#[derive(Debug, Default)]
struct Rows {
    blocks: Vec<Block>,
    len: usize,
    // 只有显式借用连续切片的旧适配器需要物化，普通读取与序列化不走这条路径。
    flat: OnceLock<Arc<[Message]>>,
}

/// 快照和轮次共享的不可变消息序列。由消息向量通过 .into() 构造。
#[derive(Clone, Debug, Default)]
pub struct SnapshotRows(Arc<Rows>);

impl SnapshotRows {
    /// 返回历史行数。
    pub fn len(&self) -> usize {
        self.0.len
    }
    /// 是否尚无历史。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// 读取指定行，越界返回 None。
    pub fn get(&self, index: usize) -> Option<&Message> {
        self.0
            .blocks
            .get(index / BLOCK)?
            .get(index % BLOCK)
            .map(AsRef::as_ref)
    }
    /// 读取最后一行。
    pub fn last(&self) -> Option<&Message> {
        self.get(self.len().checked_sub(1)?)
    }
    /// 按写入顺序遍历，无需复制旧块。
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Message> + ExactSizeIterator {
        (0..self.len()).map(|i| &self[i])
    }
    pub(super) fn appended(&self, segment: Vec<Message>) -> Self {
        if segment.is_empty() {
            return self.clone();
        }
        let mut blocks = self.0.blocks.clone();
        let len = self.len() + segment.len();
        let mut tail = if self.len() % BLOCK == 0 {
            Vec::new()
        } else {
            blocks.pop().expect("partial history block").to_vec()
        };
        for row in segment {
            tail.push(Arc::new(row));
            if tail.len() == BLOCK {
                blocks.push(std::mem::take(&mut tail).into());
            }
        }
        if !tail.is_empty() {
            blocks.push(tail.into());
        }
        Self(Arc::new(Rows {
            blocks,
            len,
            flat: OnceLock::new(),
        }))
    }
    fn contiguous(&self) -> &Arc<[Message]> {
        self.0.flat.get_or_init(|| self.iter().cloned().collect())
    }
}
impl Index<usize> for SnapshotRows {
    type Output = Message;
    fn index(&self, index: usize) -> &Message {
        self.get(index).expect("history index out of bounds")
    }
}
impl Index<RangeFrom<usize>> for SnapshotRows {
    type Output = [Message];
    fn index(&self, range: RangeFrom<usize>) -> &[Message] {
        &self.contiguous()[range]
    }
}
impl Index<Range<usize>> for SnapshotRows {
    type Output = [Message];
    fn index(&self, range: Range<usize>) -> &[Message] {
        &self.contiguous()[range]
    }
}
impl Index<RangeFull> for SnapshotRows {
    type Output = [Message];
    fn index(&self, range: RangeFull) -> &[Message] {
        &self.contiguous()[range]
    }
}
impl Index<RangeInclusive<usize>> for SnapshotRows {
    type Output = [Message];
    fn index(&self, range: RangeInclusive<usize>) -> &[Message] {
        &self.contiguous()[range]
    }
}
impl Index<RangeTo<usize>> for SnapshotRows {
    type Output = [Message];
    fn index(&self, range: RangeTo<usize>) -> &[Message] {
        &self.contiguous()[range]
    }
}
impl Index<RangeToInclusive<usize>> for SnapshotRows {
    type Output = [Message];
    fn index(&self, range: RangeToInclusive<usize>) -> &[Message] {
        &self.contiguous()[range]
    }
}
impl Deref for SnapshotRows {
    type Target = [Message];
    fn deref(&self) -> &[Message] {
        self.contiguous()
    }
}
impl PartialEq for SnapshotRows {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.iter().eq(other.iter())
    }
}
impl Eq for SnapshotRows {}
impl From<Vec<Message>> for SnapshotRows {
    fn from(rows: Vec<Message>) -> Self {
        Self::default().appended(rows)
    }
}
impl From<Arc<[Message]>> for SnapshotRows {
    fn from(rows: Arc<[Message]>) -> Self {
        rows.to_vec().into()
    }
}
impl From<SnapshotRows> for Arc<[Message]> {
    fn from(rows: SnapshotRows) -> Self {
        rows.contiguous().clone()
    }
}
impl Serialize for SnapshotRows {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}
impl<'de> Deserialize<'de> for SnapshotRows {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::<Message>::deserialize(deserializer).map(Self::from)
    }
}
impl Snapshot {
    /// 派生新的快照，原快照与其他分支保持不变。不会发布或触发存储写入。
    ///
    /// # Errors
    /// 修订号或历史长度溢出时返回错误。
    pub fn with_segment(
        &self,
        segment: Vec<Message>,
        references: Attributes,
        environment: Attributes,
    ) -> PortResult<Self> {
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| PortError::invalid("revision overflow"))?;
        self.history
            .len()
            .checked_add(segment.len())
            .ok_or_else(|| PortError::invalid("history overflow"))?;
        Ok(Self {
            revision,
            history: self.history.appended(segment),
            references,
            environment,
            degraded: self.degraded,
        })
    }
}
