use crate::model::{StoredAsset, normalize_sha1};
use sha2::{Digest, Sha256};

#[must_use]
pub fn signature(a: &StoredAsset) -> Option<Vec<u8>> {
    if !a.fingerprints_complete() {
        return None;
    }
    let mut list: Vec<_> = a
        .originals()
        .map(|r| (r.role as u8, normalize_sha1(r.sha1.as_deref()), r.bytes))
        .collect();
    list.sort_unstable();
    Some(Sha256::digest(serde_json::to_vec(&list).ok()?).to_vec())
}
pub fn preserve(old: &StoredAsset, a: &mut StoredAsset) {
    if old.revision == a.revision
        && old.fingerprints_complete()
        && a.inventory_complete
        && !a.is_offline
        && old.resources.len() == a.resources.len()
        && old.resources.iter().zip(&a.resources).all(|(o, n)| {
            o.id == n.id
                && o.role == n.role
                && o.name == n.name
                && n.bytes.is_none_or(|b| Some(b) == o.bytes)
                && n.sha1
                    .as_ref()
                    .is_none_or(|_| normalize_sha1(n.sha1.as_deref()) == o.sha1)
        })
    {
        for (o, n) in old.resources.iter().zip(&mut a.resources) {
            if n.sha1.is_none() {
                n.sha1.clone_from(&o.sha1);
                n.bytes = o.bytes;
            }
        }
    }
}
