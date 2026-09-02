//! A2A client — mirrors Java `com.openjiuwen.extensions.a2a.client`.

pub mod a2a_client_spec_mapper;
pub mod a2a_client_task_support;
pub mod a2a_remote_client;
pub mod discovery;
pub mod http;
pub mod jiuwen_a2a_remote_client_factory;
pub mod jiuwen_a2a_remote_client_provider;
pub mod merge;

pub use a2a_remote_client::LfA2aClient;
