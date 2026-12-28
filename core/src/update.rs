//! Finding out whether there is a newer version, from where GitHub's page for the latest release leads.

/// The version in the address of a release, such as `https://github.com/me/it/releases/tag/v0.3.0`.
pub fn version_in(address: &str) -> Option<&str> {
    let (_, tag) = address.trim_end().rsplit_once("/releases/tag/")?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    parts(version).map(|_| version)
}

/// Whether a version comes after another one.
pub fn is_newer(version: &str, than: &str) -> bool {
    matches!((parts(version), parts(than)), (Some(version), Some(than)) if version > than)
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let mut next = || {
        let part = parts.next()?;
        // Only what a number is made of: `parse` also takes a plus sign.
        part.bytes().all(|byte| byte.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let found = [next()?, next()?, next()?];
    parts.next().is_none().then_some(found)
}
