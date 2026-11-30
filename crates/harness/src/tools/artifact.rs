use crate::{
    runtime::*,
    services::workspace::{check, error, io, key, revision},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArtifactRef {
    pub id: String,
    pub owner: RunIdentity,
    pub bytes: u64,
    pub sha256: String,
    pub expires_at: u64,
    pub complete: bool,
}
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn directory(ctx: &ToolExecutionContext) -> PathBuf {
    ctx.workspace
        .temp_dir
        .join(revision(key(&ctx.identity).as_bytes()))
}
pub fn save(ctx: &ToolExecutionContext, bytes: &[u8], complete: bool) -> Result<ArtifactRef> {
    let dir = directory(ctx);
    fs::create_dir_all(&dir).map_err(io)?;
    let artifact = ArtifactRef {
        id: uuid::Uuid::new_v4().to_string(),
        owner: ctx.identity.clone(),
        bytes: bytes.len() as u64,
        sha256: revision(bytes),
        expires_at: now() + 86400,
        complete,
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(&artifact.id))
        .map_err(io)?;
    file.write_all(bytes).map_err(io)?;
    file.sync_all().map_err(io)?;
    let mut metadata = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(format!("{}.json", artifact.id)))
        .map_err(io)?;
    metadata
        .write_all(&serde_json::to_vec(&artifact).unwrap())
        .map_err(io)?;
    metadata.sync_all().map_err(io)?;
    Ok(artifact)
}
pub fn read(
    ctx: &ToolExecutionContext,
    reference: &ArtifactRef,
    offset: u64,
    limit: usize,
) -> Result<Vec<u8>> {
    check(ctx)?;
    if reference.owner != ctx.identity
        || uuid::Uuid::parse_str(&reference.id).is_err()
        || reference.expires_at <= now()
        || limit == 0
        || limit > 1024 * 1024
    {
        return Err(error(
            ErrorKind::InvalidInput,
            "invalid artifact ownership, expiry or page budget",
        ));
    }
    let path = directory(ctx).join(&reference.id);
    let actual: ArtifactRef =
        serde_json::from_slice(&fs::read(path.with_extension("json")).map_err(io)?)
            .map_err(|_| error(ErrorKind::Storage, "invalid artifact metadata"))?;
    if actual.sha256 != reference.sha256
        || actual.owner != ctx.identity
        || actual.bytes != reference.bytes
        || actual.expires_at <= now()
    {
        return Err(error(ErrorKind::Conflict, "artifact metadata changed"));
    }
    let mut f = fs::File::open(path).map_err(io)?;
    if f.metadata().map_err(io)?.len() != actual.bytes {
        return Err(error(ErrorKind::Conflict, "artifact bytes changed"));
    }
    let mut hasher = ring::digest::Context::new(&ring::digest::SHA256);
    let mut chunk = [0; 8192];
    loop {
        let n = f.read(&mut chunk).map_err(io)?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    let hash: String = hasher
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if hash != actual.sha256 {
        return Err(error(ErrorKind::Conflict, "artifact revision changed"));
    }
    f.seek(SeekFrom::Start(offset)).map_err(io)?;
    let mut bytes = Vec::new();
    f.take(limit as u64).read_to_end(&mut bytes).map_err(io)?;
    Ok(bytes)
}
/// Explicit host cleanup, only expired artifacts owned by this run.
pub fn cleanup(ctx: &ToolExecutionContext) -> Result<usize> {
    let dir = directory(ctx);
    if !dir.exists() {
        return Ok(0);
    }
    let mut count = 0;
    for item in fs::read_dir(&dir).map_err(io)? {
        let path = item.map_err(io)?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let a: ArtifactRef = serde_json::from_slice(&fs::read(&path).map_err(io)?)
            .map_err(|_| error(ErrorKind::Storage, "invalid artifact metadata"))?;
        if a.owner == ctx.identity && a.expires_at <= now() && uuid::Uuid::parse_str(&a.id).is_ok()
        {
            fs::remove_file(dir.join(&a.id)).map_err(io)?;
            fs::remove_file(path).map_err(io)?;
            count += 1;
        }
    }
    Ok(count)
}
