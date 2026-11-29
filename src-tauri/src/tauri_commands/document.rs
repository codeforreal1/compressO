use crate::core::document::{inspect_and_render_pdf_for_import, inspect_pdf, read_pdf_metadata};
use crate::core::domain::DocumentBasicInfo;
use crate::sys::fs::ensure_assets_dir;
use nanoid::nanoid;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use tauri::AppHandle;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DocumentImportInfo {
    pub info: DocumentBasicInfo,
    pub thumbnail_path: Option<String>,
    pub thumbnail_dimensions: Option<(u32, u32)>,
}

#[tauri::command]
pub async fn get_document_basic_info(path: String) -> Result<DocumentBasicInfo, String> {
    tokio::task::spawn_blocking(move || inspect_pdf(&PathBuf::from(&path)))
        .await
        .map_err(|e| format!("PDF inspection task failed: {e}"))?
}

#[tauri::command]
pub async fn get_document_metadata(path: String) -> Result<BTreeMap<String, String>, String> {
    tokio::task::spawn_blocking(move || read_pdf_metadata(&PathBuf::from(&path)))
        .await
        .map_err(|e| format!("PDF metadata task failed: {e}"))?
}

#[tauri::command]
pub async fn inspect_document_for_import(
    app: AppHandle,
    path: String,
) -> Result<DocumentImportInfo, String> {
    let assets_dir = ensure_assets_dir(&app)?;
    tokio::task::spawn_blocking(move || {
        let input_path = PathBuf::from(&path);
        let thumb_path = assets_dir.join(format!("doc-thumb-{}.png", nanoid!()));
        let (info, rendered) = inspect_and_render_pdf_for_import(&input_path, &thumb_path, 360)?;

        let thumbnail_path = rendered
            .is_some()
            .then(|| thumb_path.to_string_lossy().into_owned());

        Ok(DocumentImportInfo {
            info,
            thumbnail_path,
            thumbnail_dimensions: rendered,
        })
    })
    .await
    .map_err(|e| format!("PDF import inspection task failed: {e}"))?
}

#[tauri::command]
pub async fn merge_documents(
    app: AppHandle,
    input_paths: Vec<String>,
    output_id: String,
) -> Result<crate::core::domain::DocumentCompressionResult, String> {
    let assets_dir = ensure_assets_dir(&app)?;
    let file_name = format!("{output_id}.pdf");
    let output_path = assets_dir.join(&file_name);
    let output_path_clone = output_path.clone();
    let paths: Vec<PathBuf> = input_paths.into_iter().map(PathBuf::from).collect();

    tokio::task::spawn_blocking(move || {
        crate::core::document::merge_pdf_files(&paths, &output_path_clone)
    })
    .await
    .map_err(|e| format!("PDF merge task failed: {e}"))??;

    let output_str = output_path.to_string_lossy().into_owned();
    let file_metadata = Some(crate::sys::fs::get_file_metadata(&output_str)?);

    Ok(crate::core::domain::DocumentCompressionResult {
        document_id: output_id,
        file_name,
        file_path: output_str,
        file_metadata,
        is_target_size_reached: None,
        page_outputs: None,
    })
}
