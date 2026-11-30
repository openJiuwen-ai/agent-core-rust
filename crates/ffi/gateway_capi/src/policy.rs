//! 默认放行的 `GatewayPolicy`。
//!
//! 依据（方案 §六-1）：adapter 是唯一可信身份来源——`receiver.rs` 只把
//! `bindings` 里查到的 owner 写进 binding，`sender.rs` 发送前再校验一次
//! `bindings[user] == binding.owner`，store 又落在设备私有目录。SA 侧无需再叠
//! 一层业务授权；**不要**为此向 ABI 暴露回调（过度设计）。

use openjiuwen_gateway::{deps::GatewayPolicy, model::Binding, Result};

#[derive(Debug, Default)]
pub struct AllowAllPolicy;

impl GatewayPolicy for AllowAllPolicy {
    fn check_binding(&self, _binding: &Binding) -> Result<()> {
        Ok(())
    }
}
