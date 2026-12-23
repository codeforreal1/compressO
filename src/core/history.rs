//! Native persisted compression history (`app_data_dir/history.json`).
//!
//! Unified single source of truth delegating to `crate::sys::history` so
//! main-window completions, Settings → History, Drop Zone queue, and CLI all
//! share one in-memory cache and coalesced atomic writer.

pub use crate::sys::history::HistoryEntry;

use crate::core::host::AppHandle;

#[derive(Clone, Debug, Default)]
pub struct HistoryStats {
    pub total_saved_bytes: u64,
    pub total_files: usize,
    pub avg_reduction_pct: f64,
}

pub fn compute_stats(entries: &[HistoryEntry]) -> HistoryStats {
    let mut total_orig: u64 = 0;
    let mut total_out: u64 = 0;
    let mut total_saved: u64 = 0;
    for e in entries {
        total_saved = total_saved.saturating_add(e.saved_bytes());
        if let (Some(orig), Some(out)) = (e.original_size, e.output_size) {
            total_orig = total_orig.saturating_add(orig);
            total_out = total_out.saturating_add(out);
        }
    }
    let avg_reduction_pct = if total_orig > 0 && total_orig >= total_out {
        ((total_orig - total_out) as f64 / total_orig as f64) * 100.0
    } else {
        0.0
    };
    HistoryStats {
        total_saved_bytes: total_saved,
        total_files: entries.len(),
        avg_reduction_pct,
    }
}

pub fn load_history() -> Vec<HistoryEntry> {
    crate::sys::history::get_history(AppHandle::new())
}

pub fn clear_history() -> Result<(), String> {
    let app = AppHandle::new();
    crate::sys::history::clear_history(app.clone());
    crate::sys::history::flush_blocking(&app);
    Ok(())
}

pub fn append_history(entry: HistoryEntry) -> Result<Vec<HistoryEntry>, String> {
    let app = AppHandle::new();
    crate::sys::history::add_entries(&app, vec![entry]);
    Ok(crate::sys::history::get_history(app))
}

pub fn set_history_output(id: String, output_path: String, output_size: Option<u64>) {
    crate::sys::history::set_history_output(AppHandle::new(), id, output_path, output_size);
}
