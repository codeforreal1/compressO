//! Read only the application's WebView origin. Database recovery, locks and
//! compaction must never touch the user's original files.
use super::*;
use crate::core::paths::APP_IDENTIFIER;
use std::path::PathBuf;

fn keys() -> impl Iterator<Item = &'static str> {
    settings::WRITABLE_SETTING_KEYS.iter().copied().chain([
        "theme",
        "primaryColor",
        "tintedWindow",
        "tintOpacity",
        "language",
        "compareOutput",
        "showEdits",
        "outputFilePrefix",
        "watchedFolders",
        "presets",
        "presetContracts",
    ])
}

fn utf16(bytes: &[u8]) -> Result<String> {
    ensure!(bytes.len() % 2 == 0, "incomplete UTF-16 value");
    Ok(String::from_utf16(
        &bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>(),
    )?)
}

#[cfg(unix)]
fn sqlite(path: &Path) -> Result<Storage> {
    use rusqlite::{types::ValueRef, Connection, OpenFlags};
    let temp = tempfile::tempdir()?;
    let copy = temp.path().join("storage");
    fs::copy(path, &copy)?;
    // Include recent commits that WebKit hasn't checkpointed yet.
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    if Path::new(&wal).try_exists()? {
        fs::copy(wal, temp.path().join("storage-wal"))?;
    }
    let db = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt = db.prepare("SELECT key, value FROM ItemTable")?;
    let mut rows = stmt.query([])?;
    let mut map = Storage::new();
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        if !keys().any(|k| k == key) {
            continue;
        }
        let value = match row.get_ref(1)? {
            ValueRef::Blob(bytes) => utf16(bytes)?,
            ValueRef::Text(bytes) => std::str::from_utf8(bytes)?.to_owned(),
            _ => anyhow::bail!("unexpected WebKit storage type for {key}"),
        };
        map.insert(key, value);
    }
    Ok(map)
}

#[cfg(unix)]
fn discover(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) -> Result<()> {
    if depth == 0 || !dir.try_exists()? {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if ty.is_dir()
            && !matches!(
                name.as_ref(),
                "tools" | "cache" | "IndexedDB" | "CacheStorage" | "ServiceWorkers"
            )
        {
            discover(&path, depth - 1, files)?;
        } else if ty.is_file()
            && (name == "localstorage.sqlite3"
                || (name.ends_with(".localstorage") && name.contains("tauri")))
        {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn read() -> Result<Storage> {
    let home = crate::core::paths::home_dir().context("home directory unavailable")?;
    #[cfg(target_os = "macos")]
    let roots = [home
        .join("Library/WebKit")
        .join(APP_IDENTIFIER)
        .join("WebsiteData")];
    #[cfg(target_os = "linux")]
    let roots = [
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join(APP_IDENTIFIER),
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cache"))
            .join(APP_IDENTIFIER),
    ];
    let mut files = Vec::new();
    for root in roots {
        discover(&root, 7, &mut files)?;
    }
    files.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p).and_then(|m| m.modified()).ok()));
    let mut best = Storage::new();
    for file in files {
        let map = sqlite(&file).context("reading WebKit local storage")?;
        // Prefer an actual CompressO profile over a newer appearance-only origin.
        if map.contains_key("presets")
            || map.contains_key("presetContracts")
            || map.contains_key("saveLocation")
        {
            return Ok(map);
        }
        if best.is_empty() {
            best = map;
        }
    }
    Ok(best)
}

#[cfg(any(windows, test))]
fn leveldb(dir: &Path, origin: &str) -> Result<Storage> {
    use rusty_leveldb::{Options, DB};
    let temp = tempfile::tempdir()?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && entry.file_name() != "LOCK" {
            fs::copy(entry.path(), temp.path().join(entry.file_name()))?;
        }
    }
    let mut db = DB::open(
        temp.path(),
        Options {
            create_if_missing: false,
            paranoid_checks: true,
            ..Default::default()
        },
    )?;
    let snapshot = db.get_snapshot();
    let mut map = Storage::new();
    for key in keys() {
        let encoded = format!("_{origin}\0\x01{key}");
        if let Some(raw) = db.get_at(&snapshot, encoded.as_bytes())? {
            let value = match raw.split_first() {
                Some((1, bytes)) => bytes.iter().map(|&b| char::from(b)).collect(),
                Some((0, bytes)) => utf16(bytes)?,
                _ => anyhow::bail!("invalid WebView2 encoding for {key}"),
            };
            map.insert(key.into(), value);
        }
    }
    Ok(map)
}

#[cfg(windows)]
pub(super) fn read() -> Result<Storage> {
    for base in ["LOCALAPPDATA", "APPDATA"]
        .into_iter()
        .filter_map(std::env::var_os)
    {
        let dir = PathBuf::from(base)
            .join(APP_IDENTIFIER)
            .join("EBWebView/Default/Local Storage/leveldb");
        if !dir.join("CURRENT").try_exists()? {
            continue;
        }
        for origin in ["http://tauri.localhost", "https://tauri.localhost"] {
            let map = leveldb(&dir, origin)?;
            if !map.is_empty() {
                return Ok(map);
            }
        }
    }
    Ok(Storage::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn webkit_reads_wal_and_unicode_without_changing_source() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("localstorage.sqlite3");
        let conn = rusqlite::Connection::open(&path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;CREATE TABLE ItemTable(key TEXT PRIMARY KEY,value BLOB)",
        )?;
        let unicode = "東京🗂";
        conn.execute(
            "INSERT INTO ItemTable VALUES ('saveFolder',?)",
            [unicode
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()],
        )?;
        conn.execute_batch("INSERT INTO ItemTable VALUES ('outputFilePrefix',x''),('ignored','abc'),('theme','dark')")?;
        let wal = dir.path().join("localstorage.sqlite3-wal");
        let before = fs::read(&wal)?;
        let map = sqlite(&path)?;
        assert_eq!(map["saveFolder"], unicode);
        assert_eq!(map["outputFilePrefix"], "");
        assert_eq!(map["theme"], "dark");
        assert_eq!(map.len(), 3);
        assert_eq!(fs::read(wal)?, before);
        Ok(())
    }

    #[test]
    fn webview2_reads_latest_values_and_tombstones_from_copy() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let key = |name: &str| format!("_http://tauri.localhost\0\x01{name}").into_bytes();
        let text = "日本語".repeat(20000);
        let mut db = rusty_leveldb::DB::open(tmp.path(), Default::default())?;
        db.put(&key("theme"), b"\x01dark")?;
        db.put(&key("saveLocation"), b"\x01ask")?;
        db.put(
            &key("presetContracts"),
            &std::iter::once(0)
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect::<Vec<_>>(),
        )?;
        db.put(&key("outputFilePrefix"), b"\x01caf\xe9")?;
        db.put(b"_http://other.localhost\0\x01language", b"\x01fr")?;
        db.flush()?;
        drop(db);
        let mut db = rusty_leveldb::DB::open(tmp.path(), Default::default())?;
        db.delete(&key("theme"))?;
        db.put(&key("saveLocation"), b"\x01sameFolder")?;
        db.flush()?;
        let before = fs::read(tmp.path().join("CURRENT"))?;
        let result = leveldb(tmp.path(), "http://tauri.localhost")?;
        assert_eq!(result.len(), 3);
        assert_eq!(result["saveLocation"], "sameFolder");
        assert_eq!(result["outputFilePrefix"], "café");
        assert_eq!(result["presetContracts"], text);
        assert_eq!(fs::read(tmp.path().join("CURRENT"))?, before);
        Ok(())
    }
}
