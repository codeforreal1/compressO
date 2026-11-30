import { core } from '@tauri-apps/api'

import type {
  DocumentBasicInfo,
  DocumentCompressionResult,
  DocumentImportInfo,
} from '@/types/compression'

export function getDocumentBasicInfo(path: string): Promise<DocumentBasicInfo> {
  return core.invoke('get_document_basic_info', { path })
}

export function getDocumentMetadata(
  path: string,
): Promise<Record<string, string>> {
  return core.invoke('get_document_metadata', { path })
}

export function inspectDocumentForImport(
  path: string,
): Promise<DocumentImportInfo> {
  return core.invoke('inspect_document_for_import', { path })
}

export function mergeDocuments(
  inputPaths: string[],
  outputId: string,
  /** The merged PDF is compressed to fit this size (each input's target does not add up) */
  targetSizeInKB?: number,
): Promise<DocumentCompressionResult> {
  return core.invoke('merge_documents', {
    inputPaths,
    outputId,
    targetSizeInKB: targetSizeInKB ?? null,
  })
}
