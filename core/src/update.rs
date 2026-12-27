//! Finding out whether there is a newer version, from what GitHub says about the last release.

/// The version of the last release, such as `0.3.0`, in GitHub's answer.
pub fn version_in(answer: &str) -> Option<&str> {
    let (_, rest) = answer.split_once("\"tag_name\"")?;
    let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let (tag, _) = rest.split_once('"')?;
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
