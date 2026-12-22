//! A private scratch directory per encoder. Only completed outputs escape it.
//! Keep the cancellation latch across retries, including gaps between children.
use super::domain::{
    DocumentCompressionResult, FileMetadata, ImageCompressionResult, VideoCompressionResult,
};
use std::{
    collections::HashMap,
    future::Future,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tempfile::{TempDir, TempPath};

struct Job {
    scratch: TempDir,
    cancelled: Arc<AtomicBool>,
    batch_id: String,
}

tokio::task_local! { static CURRENT: Job; }

pub(super) fn assets(app: &super::host::AppHandle) -> Result<PathBuf, String> {
    CURRENT
        .try_with(|job| Ok(job.scratch.path().to_owned()))
        .unwrap_or_else(|_| crate::sys::fs::ensure_assets_dir(app))
}

pub(super) fn check() -> Result<(), String> {
    if CURRENT
        .try_with(|job| job.cancelled.load(Ordering::SeqCst))
        .unwrap_or(false)
    {
        Err("CANCELLED".into())
    } else {
        Ok(())
    }
}

pub(super) fn include_batch(ids: &mut Vec<String>) {
    let _ = CURRENT.try_with(|job| {
        if !ids.contains(&job.batch_id) {
            ids.push(job.batch_id.clone());
        }
    });
}

pub(super) fn token() -> Option<Arc<AtomicBool>> {
    CURRENT.try_with(|job| job.cancelled.clone()).ok()
}

pub(super) fn run<T: Output>(
    assets: PathBuf,
    batch_id: String,
    cancelled: Arc<AtomicBool>,
    encode: impl Future<Output = Result<T, String>>,
) -> impl Future<Output = Result<T, String>> {
    // Some codec futures contain large nested image/document state. Box
    // before wrapping them in the task-local scope to keep worker stacks small.
    let encode = Box::pin(encode);
    async move {
        let scratch = tempfile::Builder::new()
            .prefix("encode-")
            .tempdir_in(&assets)
            .map_err(|e| e.to_string())?;
        CURRENT
            .scope(
                Job {
                    scratch,
                    batch_id,
                    cancelled,
                },
                async {
                    check()?;
                    let result = encode.await;
                    check()?;
                    let mut result = result?;
                    let mut files = Publish {
                        assets: &assets,
                        moved: HashMap::new(),
                    };
                    result.publish(&mut files)?;
                    check()?;
                    // Disarm rollback only when every page/clip is available.
                    files.moved.clear();
                    Ok(result)
                },
            )
            .await
    }
}

pub(super) struct Publish<'a> {
    assets: &'a Path,
    moved: HashMap<String, String>,
}

impl Drop for Publish<'_> {
    fn drop(&mut self) {
        for path in self.moved.values() {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Publish<'_> {
    fn file(&mut self, path: &mut String) -> Result<(), String> {
        check()?;
        // Split outputs alias the first page/clip as the primary output.
        if let Some(existing) = self.moved.get(path) {
            *path = existing.clone();
            return Ok(());
        }
        let src = Path::new(path);
        if !CURRENT.with(|job| src.parent() == Some(job.scratch.path())) {
            return Err("Unexpected compression output location".into());
        }
        let name = src.file_name().ok_or("Missing output name")?;
        let mut dest = self.assets.join(name);
        if dest.exists() {
            dest = self
                .assets
                .join(format!("{}-{}", nanoid::nanoid!(), name.to_string_lossy()));
        }
        TempPath::try_from_path(src)
            .map_err(|e| e.to_string())?
            .persist_noclobber(&dest)
            .map_err(|e| e.to_string())?;
        let published = dest.to_string_lossy().into_owned();
        self.moved
            .insert(std::mem::replace(path, published.clone()), published);
        Ok(())
    }

    fn output(&mut self, path: &mut String, meta: &mut Option<FileMetadata>) -> Result<(), String> {
        self.file(path)?;
        if let Some(meta) = meta {
            meta.path.clone_from(path);
        }
        Ok(())
    }
}

pub(super) trait Output {
    fn publish(&mut self, files: &mut Publish<'_>) -> Result<(), String>;
}
impl Output for VideoCompressionResult {
    fn publish(&mut self, files: &mut Publish<'_>) -> Result<(), String> {
        files.output(&mut self.file_path, &mut self.file_metadata)?;
        for clip in &mut self.clips {
            files.output(&mut clip.file_path, &mut clip.file_metadata)?;
        }
        for alt in &mut self.other_outputs {
            files.file(&mut alt.file_path)?;
        }
        Ok(())
    }
}
impl Output for ImageCompressionResult {
    fn publish(&mut self, files: &mut Publish<'_>) -> Result<(), String> {
        files.output(&mut self.file_path, &mut self.file_metadata)
    }
}
impl Output for DocumentCompressionResult {
    fn publish(&mut self, files: &mut Publish<'_>) -> Result<(), String> {
        files.output(&mut self.file_path, &mut self.file_metadata)?;
        for page in self.page_outputs.iter_mut().flatten() {
            files.output(&mut page.file_path, &mut page.file_metadata)?;
            if let Some(thumb) = &mut page.thumbnail_path {
                files.file(thumb)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::host::AppHandle;
    use std::fs;

    fn output(path: &Path) -> ImageCompressionResult {
        ImageCompressionResult {
            image_id: "test".into(),
            file_name: "test.png".into(),
            file_path: path.display().to_string(),
            file_metadata: None,
            is_target_size_reached: None,
        }
    }

    #[tokio::test]
    async fn late_cancel_discards_files_and_does_not_overwrite_an_earlier_result() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("test.png");
        fs::write(&existing, b"keep").unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let res = run(dir.path().into(), "job".into(), flag.clone(), async {
            let scratch = assets(&AppHandle::new())?;
            fs::write(scratch.join("pass.tmp"), b"partial").unwrap();
            let path = scratch.join("test.png");
            fs::write(&path, b"cancelled").unwrap();
            flag.store(true, Ordering::SeqCst);
            Ok(output(&path))
        })
        .await;
        assert!(matches!(res,Err(ref e) if e=="CANCELLED"));
        assert_eq!(fs::read(existing).unwrap(), b"keep");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }

    #[tokio::test]
    async fn failed_multi_output_publish_rolls_back_already_moved_files() {
        let dir = tempfile::tempdir().unwrap();
        let res = run(
            dir.path().into(),
            "job".into(),
            Arc::new(AtomicBool::new(false)),
            async {
                let scratch = assets(&AppHandle::new())?;
                let path = scratch.join("test.mp4");
                fs::write(&path, b"first").unwrap();
                Ok(VideoCompressionResult {
                    video_id: "v".into(),
                    file_name: "test.mp4".into(),
                    file_path: path.display().to_string(),
                    file_metadata: None,
                    clips: vec![],
                    other_outputs: vec![super::super::domain::OutputOption {
                        file_path: scratch.join("missing.mp4").display().to_string(),
                        size: 1,
                    }],
                })
            },
        )
        .await;
        assert!(res.is_err());
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
}
