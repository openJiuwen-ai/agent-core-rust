# `openjiuwen-harness` architecture

The Rust harness follows the responsibility boundaries of `openjiuwen.harness`
without mirroring its Python package tree. Dependency direction is strict:

`openjiuwen-core runtime contracts → generic harness → capability profile/product adapter → host application`

The generic layer consists of `HarnessBuilder`, `HarnessRuntimeFactory`,
`ToolCatalog`, `CapabilityProvider`, and `HarnessRailFactory`. It owns assembly
and validation, but not UI, session routing, approvals, or product policy.

Reusable host integrations live under `services`; model-facing adapters live
under `tools`; run-local callbacks live under `rails`; durable child lifecycle
lives under `subagents`; sandbox policy lives under `security`. The optional
`profiles::coding::CodingProfile` only selects standard coding capabilities.

`jiuwenswarm-rust` is a consumer of these public boundaries. It contributes its
own todo, planning, browser, automation, catalog and interaction tools through a
catalog provider. No harness module may depend on a `swarm-*` crate.

The refactor does not change snapshots, SQLite tables, events, leases, recovery,
cancellation, or the native ReAct loop in `openjiuwen-core`.
